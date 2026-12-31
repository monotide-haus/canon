//! The cursor of atip/1 1.2 in canon (`canon-0-35-canon-cursor-1-2`, scenarios `atip.canoncursor.*`), against the built
//! binary: the binding is `atip::cursor`'s (explicit arguments, an explicit default, the value `CANON_ROLE` supplied for
//! `--as`, canon's own flag-only options), the next page is written from the call's own arguments, `--all` continues a
//! `--limit` listing, and `limit`, `cursor`, `all` and `fields` are flag-only: a document cannot carry them.
//!
//! Tests are named by scenario id (`atip_canoncursor_01_…` proves `atip.canoncursor.01`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
#[path = "support/step.rs"]
mod step;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

fn canon_in(dir: &Path, args: &[&str], env: &[(&str, &str)], stdin: Option<&str>) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .current_dir(dir)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "atip-canoncursor")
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
    canon_in(dir, args, &[], None)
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

fn ok(dir: &Path, args: &[&str]) {
    let out = canon(dir, args);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repo with three subjects, a change with three findings, a feature with three scenarios, two of them divergent. Committed.
fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    ok(repo, &["init", "--no-harness"]);
    for subject in ["demo", "demo-two", "demo-three"] {
        ok(
            repo,
            &[
                "subjects",
                "create",
                "--id",
                subject,
                "--domain",
                "dev",
                "--title",
                &format!("Title {subject}"),
            ],
        );
    }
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
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-logout",
            "--subject",
            "demo-two",
            "--title",
            "Add logout",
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
    for n in 1..=3 {
        ok(
            repo,
            &[
                "scenarios",
                "create",
                "--id",
                &format!("auth.login.0{n}"),
                "--title",
                &format!("Case {n}"),
                "--feature",
                ".canon/specs/kind=feature/area=auth/login.feature",
            ],
        );
    }
    ok(repo, &["inventory", "sync"]);
    for args in [
        &["init", "-q"][..],
        &["add", "-A"],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "fixture",
        ],
    ] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(repo)
                .status()
                .unwrap()
                .success()
        );
    }
    for n in 1..=3 {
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
                &n.to_string(),
                "--severity",
                "should-fix",
                "--introduced-unknown",
                "--actor",
                "unit-1",
                "--summary",
                &format!("Finding {n}"),
            ],
        );
    }
    for n in 1..=2 {
        ok(
            repo,
            &[
                "divergences",
                "add",
                &format!("auth.login.0{n}"),
                "--project",
                "root",
                "--actor",
                "alice",
                "--role",
                "reviewer",
            ],
        );
    }
    dir
}

/// Every file under `dir` (but `.git`) with its bytes: what a refused call must leave as it found it.
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, at: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(at).unwrap().flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.insert(
                    path.strip_prefix(root).unwrap().display().to_string(),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// The four paged commands, each with the arguments that select its records (and `--json`).
fn listings() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("query", vec!["query", "--kind", "subject", "--json"]),
        (
            "findings list",
            vec!["findings", "list", "--change", "add-login", "--json"],
        ),
        ("divergences list", vec!["divergences", "list", "--json"]),
        ("export", vec!["export", "--kind", "subject", "--json"]),
    ]
}

/// `args` followed by `extra`.
fn with(args: &[&str], extra: &[&str]) -> Vec<String> {
    args.iter()
        .chain(extra.iter())
        .map(ToString::to_string)
        .collect()
}

fn run(dir: &Path, args: &[String], env: &[(&str, &str)]) -> Output {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    canon_in(dir, &words, env, None)
}

/// The first page of `args` with `extra` (`--limit 1`...) and the call `meta.next[0]` gives for the next one.
fn first_page(
    dir: &Path,
    args: &[&str],
    extra: &[&str],
    env: &[(&str, &str)],
) -> (Value, Vec<String>) {
    let document = json(&run(dir, &with(args, extra), env));
    assert_eq!(document["ok"], true, "{args:?} {extra:?}: {document}");
    let next: Vec<String> = step::argv(&document["meta"]["next"][0]);
    (document, next)
}

fn cursor_of(next: &[String]) -> String {
    next.iter()
        .find_map(|word| word.strip_prefix("--cursor="))
        .unwrap_or_else(|| panic!("a --cursor= word in {next:?}"))
        .to_string()
}

/// `(exit, code, reason, field)` of a refusal.
fn refusal(output: &Output) -> (Option<i32>, String, Option<String>, Option<String>) {
    let error = json(output)["error"].clone();
    (
        output.status.code(),
        error["code"].as_str().unwrap_or_default().to_string(),
        error["reason"].as_str().map(str::to_string),
        error["field"].as_str().map(str::to_string),
    )
}

fn refused_cursor(output: &Output, reason: &str, what: &str) {
    assert_eq!(
        refusal(output),
        (
            Some(2),
            "CURSOR_INVALID".to_string(),
            Some(reason.to_string()),
            Some("/cursor".to_string())
        ),
        "{what}: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

/// `next` with its `--cursor=` word replaced by the one of `cursor`, and `extra` before it.
fn resumed(next: &[String], cursor: &str, extra: &[&str]) -> Vec<String> {
    let mut call: Vec<String> = next
        .iter()
        .filter(|word| !word.starts_with("--cursor="))
        .cloned()
        .collect();
    call.extend(extra.iter().map(ToString::to_string));
    call.push(format!("--cursor={cursor}"));
    call
}

/// What a call says, whether typed or named by a step: its operation words, its control arguments (`limit`, `cursor`, `fields`, `all`) and the
/// document of the other arguments (`--input`). A typed `--name value` is the pair `name: value` of the document, a step carries the same in `--input`.
#[derive(Debug, PartialEq)]
struct Call {
    words: Vec<String>,
    controls: BTreeMap<String, String>,
    document: Value,
}

fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in name.chars() {
        if c == '-' {
            up = true;
        } else if up {
            out.push(c.to_ascii_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The call a typed line says (`--name value` pairs; a switch alone), without `--json`.
fn typed(args: &[&str]) -> Call {
    let mut call = Call {
        words: Vec::new(),
        controls: BTreeMap::new(),
        document: serde_json::json!({}),
    };
    let mut words = args.iter().peekable();
    while let Some(word) = words.next() {
        let Some(name) = word.strip_prefix("--") else {
            call.words.push(word.to_string());
            continue;
        };
        if name == "json" {
            continue;
        }
        let (name, value) = match name.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None if words.peek().is_some_and(|next| !next.starts_with("--")) => {
                (name, words.next().map(ToString::to_string))
            }
            None => (name, None),
        };
        match (name, value) {
            ("all", None) => drop(call.controls.insert("all".into(), String::new())),
            ("limit", Some(value)) => drop(
                call.controls
                    .insert("limit".into(), value.trim_start_matches('0').to_string()),
            ),
            ("cursor" | "fields", Some(value)) => drop(call.controls.insert(name.into(), value)),
            (name, Some(value)) => call.document[camel(name)] = Value::String(value),
            (name, None) => call.document[camel(name)] = Value::Bool(true),
        }
    }
    call
}

/// The call a step's argv says (`atip::Step::to_argv`): the control arguments as `--name=value`, the rest as `--input=<JSON>`.
fn stepped(argv: &[String]) -> Call {
    let mut call = Call {
        words: Vec::new(),
        controls: BTreeMap::new(),
        document: serde_json::json!({}),
    };
    for word in argv {
        if let Some(document) = word.strip_prefix("--input=") {
            call.document = serde_json::from_str(document)
                .unwrap_or_else(|e| panic!("--input is JSON ({e}): {word}"));
        } else if let Some((name, value)) = word
            .strip_prefix("--")
            .and_then(|rest| rest.split_once('='))
        {
            call.controls.insert(name.to_string(), value.to_string());
        } else if word == "--all" {
            call.controls.insert("all".into(), String::new());
        } else if word != "--json" {
            call.words.push(word.clone());
        }
    }
    call
}

#[test]
fn atip_canoncursor_01_the_next_call_holds_the_explicit_arguments_and_the_cursor_and_nothing_else()
{
    let repo = fixture();
    for (name, args) in listings() {
        // The explicit arguments, as the step writes them (the controls as options, the rest in `--input`), and the cursor: no default, no `--repo`, no `--as`.
        let (document, next) = first_page(repo.path(), &args, &["--limit", "1"], &[]);
        let cursor = document["meta"]["page"]["nextCursor"].as_str().unwrap();
        let mut want = typed(
            &with(&args, &["--limit", "1"])
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        want.controls.insert("cursor".into(), cursor.to_string());
        assert_eq!(stepped(&next), want, "{name}: {next:?}");
        assert_eq!(cursor_of(&next), cursor, "{name}");
        // `--repo` and `--as` are given on the line, so they are carried; the value CANON_ROLE supplied is not.
        let (_, carried) = first_page(
            repo.path(),
            &args,
            &["--limit", "1", "--repo", ".", "--as", "reviewer"],
            &[],
        );
        let carried = stepped(&carried).document;
        assert!(
            carried["repo"] == "." && carried["as"] == "reviewer",
            "{name}: {carried}"
        );
        let (_, from_env) = first_page(
            repo.path(),
            &args,
            &["--limit", "1"],
            &[("CANON_ROLE", "reviewer")],
        );
        let from_env = stepped(&from_env).document;
        assert!(
            from_env.get("as").is_none() && from_env.get("repo").is_none(),
            "{name}: {from_env}"
        );
        // A spelling the contract does not know is refused, not read as another number: `--limit 01` is not the integer 1.
        let spelled = canon(
            repo.path(),
            &with(&args, &["--limit", "01"])
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        assert_eq!(
            refusal(&spelled),
            (
                Some(2),
                "INPUT_INVALID".to_string(),
                Some("INVALID_VALUE".to_string()),
                Some("/limit".to_string())
            ),
            "{name}: {}",
            String::from_utf8_lossy(&spelled.stdout)
        );
        // The call is run as it is, page after page, and the pages cover every record once.
        let mut call = next;
        let mut seen = 1;
        loop {
            let page = json(&run(repo.path(), &call, &[]));
            assert_eq!(page["ok"], true, "{name}: {page}");
            seen += page["meta"]["page"]["returned"].as_u64().unwrap();
            match page["meta"]["next"].get(0) {
                Some(step) if page["meta"]["page"].get("nextCursor").is_some() => {
                    call = step::argv(step);
                }
                _ => {
                    assert_eq!(
                        seen,
                        page["meta"]["page"]["total"].as_u64().unwrap(),
                        "{name}: every record once"
                    );
                    break;
                }
            }
        }
    }
}

#[test]
fn atip_canoncursor_02_the_environment_and_an_explicit_default_bind_the_cursor_and_the_page_size_does_not()
 {
    let repo = fixture();
    for (name, args) in listings() {
        let (_, plain) = first_page(repo.path(), &args, &["--limit", "1"], &[]);
        let cursor = cursor_of(&plain);
        let before = snapshot(repo.path());
        // CANON_ROLE set, changed or explicit: another call.
        for (what, extra, env) in [
            ("CANON_ROLE set", vec![], vec![("CANON_ROLE", "reviewer")]),
            (
                "CANON_ROLE set to the other role",
                vec![],
                vec![("CANON_ROLE", "planner")],
            ),
            ("--as given", vec!["--as", "reviewer"], vec![]),
            (
                "--as given and CANON_ROLE set to the same",
                vec!["--as", "reviewer"],
                vec![("CANON_ROLE", "reviewer")],
            ),
            ("--repo given with its default", vec!["--repo", "."], vec![]),
        ] {
            let call = resumed(&with(&args, &["--limit=1"]), &cursor, &extra);
            refused_cursor(
                &run(repo.path(), &call, &env),
                "ARGUMENTS_CHANGED",
                &format!("{name}: {what}"),
            );
        }
        assert_eq!(
            snapshot(repo.path()),
            before,
            "{name}: a refusal writes nothing"
        );
        // A cursor issued under CANON_ROLE continues under the same one and only under it.
        let (_, issued) = first_page(
            repo.path(),
            &args,
            &["--limit", "1"],
            &[("CANON_ROLE", "reviewer")],
        );
        let under = cursor_of(&issued);
        let same = run(
            repo.path(),
            &resumed(&with(&args, &["--limit=1"]), &under, &[]),
            &[("CANON_ROLE", "reviewer")],
        );
        assert!(
            same.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&same.stdout)
        );
        let dropped = run(
            repo.path(),
            &resumed(&with(&args, &["--limit=1"]), &under, &[]),
            &[],
        );
        refused_cursor(
            &dropped,
            "ARGUMENTS_CHANGED",
            &format!("{name}: CANON_ROLE dropped"),
        );
        // An explicit default dropped.
        let (_, with_repo) = first_page(repo.path(), &args, &["--limit", "1", "--repo", "."], &[]);
        let dropped = run(
            repo.path(),
            &resumed(&with(&args, &["--limit=1"]), &cursor_of(&with_repo), &[]),
            &[],
        );
        refused_cursor(
            &dropped,
            "ARGUMENTS_CHANGED",
            &format!("{name}: --repo dropped"),
        );
        // `--limit`, `--fields` and `--json` do not change the place.
        let wider = run(
            repo.path(),
            &resumed(&with(&args, &["--limit=2"]), &cursor, &[]),
            &[],
        );
        assert!(
            wider.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&wider.stdout)
        );
        let fields = match name {
            "findings list" => "summary",
            "divergences list" => "state",
            "export" => "kind",
            _ => "subject_id",
        };
        let projected = run(
            repo.path(),
            &resumed(&with(&args, &["--limit=1"]), &cursor, &["--fields", fields]),
            &[],
        );
        assert!(
            projected.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&projected.stdout)
        );
        let text: Vec<String> = resumed(&with(&args, &["--limit=1"]), &cursor, &[])
            .into_iter()
            .filter(|word| word != "--json")
            .collect();
        let in_text = run(repo.path(), &text, &[]);
        assert!(
            in_text.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&in_text.stderr)
        );
    }
}

#[test]
fn atip_canoncursor_03_the_cursor_is_one_ascii_word_and_a_changed_character_is_foreign() {
    let repo = fixture();
    // The cursor is bound to its call, not hidden: its position is the base64url text of the record's key, which is not promised to be unreadable.
    for (name, args) in listings() {
        let (_, next) = first_page(repo.path(), &args, &["--limit", "1"], &[]);
        let cursor = cursor_of(&next);
        assert!(
            cursor
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte)),
            "{name}: one word of ASCII without quotes or whitespace, so it is an argv word as it is: {cursor}"
        );
        // A character of a cursor, changed, is no cursor of this command (the crate's check covers the whole text).
        for at in (0..cursor.len()).step_by(5).chain([cursor.len() - 1]) {
            let mut bytes = cursor.clone().into_bytes();
            bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
            let changed = String::from_utf8(bytes).unwrap();
            let call = resumed(&next, &changed, &[]);
            refused_cursor(
                &run(repo.path(), &call, &[]),
                "FOREIGN",
                &format!("{name}: character {at} changed"),
            );
        }
    }
}

#[test]
fn atip_canoncursor_04_all_in_place_of_limit_reads_the_rest_without_refusal() {
    let repo = fixture();
    for (name, args) in listings() {
        let (first, next) = first_page(repo.path(), &args, &["--limit", "1"], &[]);
        let total = first["meta"]["page"]["total"].as_u64().unwrap();
        let call: Vec<String> = next
            .iter()
            .map(|word| {
                if word == "--limit=1" {
                    "--all".to_string()
                } else {
                    word.clone()
                }
            })
            .collect();
        assert!(call.iter().any(|word| word == "--all"), "{name}: {call:?}");
        let rest = json(&run(repo.path(), &call, &[]));
        assert_eq!(rest["ok"], true, "{name}: {rest}");
        assert_eq!(
            rest["meta"]["page"]["returned"].as_u64().unwrap(),
            total - 1,
            "{name}: the rest"
        );
        assert!(
            rest["meta"]["page"].get("nextCursor").is_none(),
            "{name}: {rest}"
        );
    }
}

#[test]
fn atip_canoncursor_05_limit_with_all_is_usage_naming_the_first_name_of_the_rule() {
    let repo = fixture();
    let before = snapshot(repo.path());
    for (name, args) in listings() {
        // `field` is the second given name of the rule's `names` (`limit`, `all`): the argument to remove, whichever the line wrote first (ATIP-0034 3.2).
        for (order, field) in [
            (["--limit", "1", "--all"], "/all"),
            (["--all", "--limit", "1"], "/all"),
        ] {
            let output = canon(
                repo.path(),
                &args.iter().copied().chain(order).collect::<Vec<_>>(),
            );
            assert_eq!(
                refusal(&output),
                (
                    Some(2),
                    "INPUT_INVALID".to_string(),
                    Some("CONSTRAINT".to_string()),
                    Some(field.to_string())
                ),
                "{name} {order:?}: {}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }
    assert_eq!(snapshot(repo.path()), before);
}

#[test]
fn atip_canoncursor_06_other_arguments_are_arguments_changed_another_command_is_foreign_and_a_gone_record_is_expired()
 {
    let repo = fixture();
    let other = fixture();
    let changed: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
        (
            "query --kind",
            vec!["query", "--kind", "subject", "--json"],
            vec!["query", "--kind", "change", "--json"],
        ),
        (
            "query filter",
            vec!["query", "--kind", "subject", "--json"],
            vec!["query", "--kind", "subject", "--domain", "dev", "--json"],
        ),
        (
            "finding list --change",
            vec!["findings", "list", "--change", "add-login", "--json"],
            vec!["findings", "list", "--change", "add-logout", "--json"],
        ),
        (
            "finding list --open",
            vec!["findings", "list", "--change", "add-login", "--json"],
            vec![
                "findings",
                "list",
                "--change",
                "add-login",
                "--open",
                "--json",
            ],
        ),
        (
            "divergence list --as-of",
            vec!["divergences", "list", "--json"],
            vec!["divergences", "list", "--as-of", "2030-01-01", "--json"],
        ),
        (
            "export --kind",
            vec!["export", "--kind", "subject", "--json"],
            vec!["export", "--kind", "change", "--json"],
        ),
    ];
    for (what, issued, called) in changed {
        let (_, next) = first_page(repo.path(), &issued, &["--limit", "1"], &[]);
        let call = resumed(&with(&called, &["--limit=1"]), &cursor_of(&next), &[]);
        refused_cursor(&run(repo.path(), &call, &[]), "ARGUMENTS_CHANGED", what);
    }
    // Another `--repo`: the cursor was issued with the first one.
    let (first, second) = (
        repo.path().to_str().unwrap(),
        other.path().to_str().unwrap(),
    );
    let (_, next) = first_page(
        repo.path(),
        &["query", "--kind", "subject", "--json"],
        &["--limit", "1", "--repo", first],
        &[],
    );
    let call = resumed(
        &["query", "--kind=subject", "--json", "--limit=1"].map(String::from),
        &cursor_of(&next),
        &["--repo", second],
    );
    refused_cursor(
        &run(other.path(), &call, &[]),
        "ARGUMENTS_CHANGED",
        "another --repo",
    );
    // Another command's cursor.
    let (_, finding_next) = first_page(
        repo.path(),
        &["findings", "list", "--change", "add-login", "--json"],
        &["--limit", "1"],
        &[],
    );
    let foreign = run(
        repo.path(),
        &[
            "query",
            "--kind",
            "subject",
            "--json",
            "--cursor",
            &cursor_of(&finding_next),
        ]
        .map(String::from),
        &[],
    );
    refused_cursor(&foreign, "FOREIGN", "another command's cursor");
    // The record the cursor points after is gone.
    let ledger = repo.path().join(".canon/ledger/kind=finding");
    let first_finding = records::record_files(&ledger)
        .into_iter()
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("add-login_1_1_")
        })
        .expect("the first finding's file");
    std::fs::remove_file(first_finding).unwrap();
    let expired = run(
        repo.path(),
        &resumed(&finding_next, &cursor_of(&finding_next), &[]),
        &[],
    );
    refused_cursor(&expired, "EXPIRED", "the record is gone");
}

#[test]
fn atip_canoncursor_07_a_refused_cursor_writes_nothing_and_an_export_refusal_writes_no_audit_line()
{
    let repo = fixture();
    let out = repo.path().join("out.json");
    let out = out.to_str().unwrap();
    let (_, next) = first_page(
        repo.path(),
        &["export", "--kind", "subject", "--json"],
        &["--limit", "1", "--output", out],
        &[],
    );
    let cursor = cursor_of(&next);
    // The first page wrote its file and its audit line; what a refusal must leave alone is what is there now.
    std::fs::remove_file(out).unwrap();
    let before = snapshot(repo.path());
    let refused = [
        resumed(
            &[
                "export",
                "--kind=subject",
                "--json",
                "--limit=1",
                &format!("--output={out}"),
            ]
            .map(String::from),
            &cursor,
            &["--dry-run"],
        ),
        resumed(
            &[
                "export",
                "--kind=change",
                "--json",
                "--limit=1",
                &format!("--output={out}"),
            ]
            .map(String::from),
            &cursor,
            &[],
        ),
        resumed(
            &[
                "export",
                "--kind=subject",
                "--json",
                "--limit=1",
                &format!("--output={out}"),
            ]
            .map(String::from),
            "not-a-cursor",
            &[],
        ),
    ];
    for call in &refused {
        let output = run(repo.path(), call, &[]);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{call:?}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(json(&output)["error"]["code"], "CURSOR_INVALID");
    }
    assert!(!Path::new(out).exists(), "no file");
    assert_eq!(
        snapshot(repo.path()),
        before,
        "no file, no audit line, nothing"
    );
    // The same export with its own cursor does write: the audit line is what the refusals did not add.
    let good = run(repo.path(), &next, &[]);
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stdout)
    );
    assert_ne!(
        snapshot(repo.path()),
        before,
        "a real run writes the file and its audit line"
    );
    // The three listings that write nothing are left as they are too.
    for (name, args) in listings().into_iter().filter(|(name, _)| *name != "export") {
        let (_, next) = first_page(repo.path(), &args, &["--limit", "1"], &[]);
        let before = snapshot(repo.path());
        for call in [
            resumed(&next, "not-a-cursor", &[]),
            resumed(&next, &cursor, &[]),
        ] {
            assert_eq!(
                run(repo.path(), &call, &[]).status.code(),
                Some(2),
                "{name}"
            );
        }
        assert_eq!(snapshot(repo.path()), before, "{name}");
    }
}

#[test]
fn atip_canoncursor_08_fields_is_checked_the_same_in_text_mode_and_in_json_mode() {
    let repo = fixture();
    let before = snapshot(repo.path());
    for (name, args) in listings() {
        let json_call: Vec<&str> = args.iter().copied().chain(["--fields", "nosuch"]).collect();
        let text_call: Vec<&str> = args
            .iter()
            .copied()
            .filter(|word| *word != "--json")
            .chain(["--fields", "nosuch"])
            .collect();
        let in_json = canon(repo.path(), &json_call);
        let error = json(&in_json)["error"].clone();
        assert_eq!(
            (
                in_json.status.code(),
                error["code"].as_str(),
                error["field"].as_str()
            ),
            (Some(2), Some("INPUT_INVALID"), Some("/fields/0")),
            "{name}: {error}"
        );
        let expected = error["expected"]
            .as_array()
            .expect("the declared paths")
            .iter()
            .map(|path| path.as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        let in_text = canon(repo.path(), &text_call);
        assert_eq!(in_text.status.code(), Some(2), "{name}");
        assert!(
            in_text.stdout.is_empty(),
            "{name}: a refusal prints no report"
        );
        let stderr = String::from_utf8_lossy(&in_text.stderr);
        assert!(
            stderr.starts_with("canon: INPUT_INVALID:") && stderr.contains("field: /fields/0"),
            "{name}: {stderr}"
        );
        assert!(
            stderr.contains(&format!("expected: {}", expected[0])),
            "{name}: the same declared paths: {stderr}"
        );
    }
    assert_eq!(snapshot(repo.path()), before);
}

#[test]
fn atip_canoncursor_09_limit_cursor_all_and_fields_are_the_reserved_control_arguments_of_the_paged_operations()
 {
    let repo = fixture();
    let catalog = &canon_cli::spec::projection().catalog;
    for operation in ["query", "findings.list", "divergences.list", "export"] {
        let doc = catalog
            .operation(operation)
            .unwrap_or_else(|| panic!("`{operation}` is an operation of the catalog"));
        let arguments = catalog.full_arguments(doc);
        for name in ["limit", "cursor", "all", "fields"] {
            let argument = arguments
                .iter()
                .find(|argument| argument["name"] == name)
                .unwrap_or_else(|| panic!("{operation}: --{name} is an argument"));
            assert!(atip::step::is_control(name), "{name} is a control argument");
            assert!(
                argument.get("flagOnly").is_none(),
                "{operation}: --{name} has no flagOnly member: {argument}"
            );
        }
        let words: Vec<&str> = operation.split('.').collect();
        let output = canon(
            repo.path(),
            &[words.as_slice(), &["--input", r#"{"limit":5}"#, "--json"]].concat(),
        );
        assert_eq!(
            refusal(&output),
            (
                Some(2),
                "INPUT_INVALID".to_string(),
                Some("CONTROL_IN_DOCUMENT".to_string()),
                Some("/limit".to_string())
            ),
            "{operation}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}

#[test]
fn atip_canoncursor_10_a_flag_only_key_of_a_document_is_flag_only_key_at_its_pointer() {
    let repo = fixture();
    let before = snapshot(repo.path());
    let out = repo.path().join("out.json");
    for (document, field) in [
        (r#"{"kind":"subject","limit":5}"#, "/limit"),
        (r#"{"kind":"subject","cursor":"x"}"#, "/cursor"),
        (r#"{"kind":"subject","all":true}"#, "/all"),
        (r#"{"kind":"subject","fields":"kind"}"#, "/fields"),
        (r#"{"limit":5}"#, "/limit"),
    ] {
        let output = canon(repo.path(), &["export", "--input", document, "--json"]);
        assert_eq!(
            refusal(&output),
            (
                Some(2),
                "INPUT_INVALID".to_string(),
                Some("CONTROL_IN_DOCUMENT".to_string()),
                Some(field.to_string())
            ),
            "{document}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
    // An element of a batch is pointed at by its index.
    let batch = format!(
        r#"[{{"kind":"subject","output":"{}"}},{{"kind":"subject","limit":5}}]"#,
        out.display()
    );
    let output = canon(repo.path(), &["export", "--input", &batch, "--json"]);
    assert_eq!(
        refusal(&output),
        (
            Some(2),
            "INPUT_INVALID".to_string(),
            Some("CONTROL_IN_DOCUMENT".to_string()),
            Some("/1/limit".to_string())
        ),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(!out.exists(), "nothing of the batch ran");
    assert_eq!(
        snapshot(repo.path()),
        before,
        "nothing was written, no audit line included"
    );
    // The same documents with the option on the command line are accepted.
    assert!(
        canon(
            repo.path(),
            &[
                "export",
                "--input",
                r#"{"kind":"subject"}"#,
                "--limit",
                "1",
                "--json"
            ]
        )
        .status
        .success()
    );
}

/// A cursor the 0.34 binary issued for `canon query --kind subject --limit 1 --json` (hex of `query`, a unit separator, an 8-byte binding in hex, a unit separator and the key).
const CURSOR_0_34: &str = "71756572791f333761646335626464396164313835301f323032362d31312d30325431333a33343a34392e3235333639332b30303a30307c617c34396130343064362331";

#[test]
fn atip_canoncursor_12_a_cursor_of_0_34_is_foreign() {
    let repo = fixture();
    let before = snapshot(repo.path());
    for args in [
        vec!["query", "--kind", "subject", "--limit", "1", "--json"],
        vec!["query", "--kind", "subject", "--json"],
        vec!["findings", "list", "--change", "add-login", "--json"],
        vec!["divergences", "list", "--json"],
        vec!["export", "--kind", "subject", "--json"],
    ] {
        let call: Vec<&str> = args
            .iter()
            .copied()
            .chain(["--cursor", CURSOR_0_34])
            .collect();
        refused_cursor(&canon(repo.path(), &call), "FOREIGN", &format!("{args:?}"));
    }
    assert_eq!(snapshot(repo.path()), before);
}

#[test]
fn atip_canoncursor_14_a_call_given_by_input_is_carried_as_argv_options() {
    let repo = fixture();
    for (what, args, stdin) in [
        (
            "inline",
            vec![
                "export",
                "--input",
                r#"{"kind":"subject"}"#,
                "--limit",
                "1",
                "--json",
            ],
            None,
        ),
        (
            "stdin",
            vec!["export", "--input", "-", "--limit", "1", "--json"],
            Some(r#"{"kind":"subject"}"#),
        ),
    ] {
        let first = canon_in(repo.path(), &args, &[], stdin);
        let document = json(&first);
        assert_eq!(document["ok"], true, "{what}: {document}");
        let next: Vec<String> = step::argv(&document["meta"]["next"][0]);
        assert!(
            !next.iter().any(|word| word == "--input" || word == "-"),
            "{what}: {next:?}"
        );
        // A step carries the document it was given: the control arguments as options, the rest in `--input`, never the `-` of the first call.
        let call = stepped(&next);
        assert_eq!(
            (
                call.document,
                call.controls.get("limit").map(String::as_str)
            ),
            (serde_json::json!({"kind": "subject"}), Some("1")),
            "{what}: {next:?}"
        );
        // Run as it is, with no stdin: the next page is read.
        let second = json(&run(repo.path(), &next, &[]));
        assert_eq!(second["ok"], true, "{what}: {second}");
        assert_eq!(second["meta"]["page"]["returned"], 1, "{what}");
        // The same call as arguments is the same call: the cursor continues it.
        let (_, spelled) = first_page(
            repo.path(),
            &["export", "--json"],
            &["--kind", "subject", "--limit", "1"],
            &[],
        );
        assert_eq!(
            cursor_of(&spelled),
            cursor_of(&next),
            "{what}: a document and the line say the same"
        );
    }
}

#[test]
fn atip_canoncursor_15_a_fields_value_that_cannot_be_read_is_the_same_usage_in_text_mode_and_in_json_mode()
 {
    let repo = fixture();
    // A path the command always keeps (`round`) or another output's (`summary`) cannot be selected: it is refused like an unknown one.
    let bad: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "an unknown path",
            vec!["query", "--kind", "subject"],
            "nosuch",
        ),
        ("the empty value", vec!["query", "--kind", "subject"], ""),
        (
            "a trailing comma",
            vec!["query", "--kind", "subject"],
            "subject_id,",
        ),
        (
            "an array path on a scalar",
            vec!["query", "--kind", "subject"],
            "subject_id[]",
        ),
        (
            "an unclosed bracketed key",
            vec!["query", "--kind", "subject"],
            "a[\"b",
        ),
        (
            "an unknown path",
            vec!["findings", "list", "--change", "add-login"],
            "nosuch",
        ),
        (
            "a kept path",
            vec!["findings", "list", "--change", "add-login"],
            "round",
        ),
        (
            "an unclosed bracketed key",
            vec!["findings", "list", "--change", "add-login"],
            "a[\"b",
        ),
        ("an unknown path", vec!["divergences", "list"], "nosuch"),
        ("the empty value", vec!["divergences", "list"], ""),
        (
            "a path of another output",
            vec!["divergences", "list"],
            "summary",
        ),
        (
            "an unknown path",
            vec!["export", "--kind", "subject"],
            "nosuch",
        ),
        (
            "a trailing comma",
            vec!["export", "--kind", "subject"],
            "kind,",
        ),
        (
            "a dotted path into a leaf",
            vec!["export", "--kind", "subject"],
            "digest.value",
        ),
    ];
    let before = snapshot(repo.path());
    for (what, args, value) in bad {
        let json_call: Vec<&str> = args
            .iter()
            .copied()
            .chain(["--fields", value, "--json"])
            .collect();
        let text_call: Vec<&str> = args.iter().copied().chain(["--fields", value]).collect();
        let in_json = canon(repo.path(), &json_call);
        let error = json(&in_json)["error"].clone();
        assert_eq!(
            (
                in_json.status.code(),
                error["code"].as_str(),
                error["reason"].as_str()
            ),
            (Some(2), Some("INPUT_INVALID"), Some("INVALID_VALUE")),
            "{args:?} {what}: {error}"
        );
        assert!(
            error["field"]
                .as_str()
                .is_some_and(|p| p.starts_with("/fields/")),
            "{args:?} {what}: {error}"
        );
        if what == "an unknown path" {
            assert!(
                error["expected"]
                    .as_array()
                    .is_some_and(|paths| !paths.is_empty()),
                "{args:?} {what}: the declared paths: {error}"
            );
        }
        let in_text = canon(repo.path(), &text_call);
        assert_eq!(in_text.status.code(), Some(2), "{args:?} {what}");
        assert!(
            in_text.stdout.is_empty(),
            "{args:?} {what}: a refusal prints no report"
        );
        let stderr = String::from_utf8_lossy(&in_text.stderr);
        assert!(
            stderr.starts_with("canon: INPUT_INVALID:") && stderr.contains("field: /fields"),
            "{args:?} {what}: {stderr}"
        );
        assert_eq!(
            snapshot(repo.path()),
            before,
            "{args:?} {what}: a refusal writes nothing"
        );
    }
}

/// `args` cut into its command words and its options: each `--name` with the value that follows it, if the next word is not another option.
fn split_options(args: &[&str]) -> (Vec<String>, Vec<(String, Option<String>)>) {
    let at = args
        .iter()
        .position(|word| word.starts_with("--"))
        .unwrap_or(args.len());
    let words = args[..at].iter().map(ToString::to_string).collect();
    let mut options = Vec::new();
    let mut rest = args[at..].iter().peekable();
    while let Some(name) = rest.next() {
        let value = rest
            .next_if(|next| !next.starts_with("--"))
            .map(ToString::to_string);
        options.push((name.to_string(), value));
    }
    (words, options)
}

#[test]
fn atip_canoncursor_16_a_cursor_continues_the_same_call_written_in_another_order_or_spelling() {
    let repo = fixture();
    for (name, args) in listings() {
        let (_, next) = first_page(repo.path(), &args, &["--limit", "1"], &[]);
        let cursor = cursor_of(&next);
        let straight = json(&run(
            repo.path(),
            &resumed(&with(&args, &["--limit=1"]), &cursor, &[]),
            &[],
        ));
        assert_eq!(straight["ok"], true, "{name}: {straight}");
        // What the page holds, without the moment a listing was read at.
        let place = |page: &Value| -> Value {
            let mut data = page["data"].clone();
            if let Some(members) = data.as_object_mut() {
                members.remove("asOf");
            }
            data
        };
        let (words, options) = split_options(&args);
        let apart = |options: &[(String, Option<String>)]| -> Vec<String> {
            options
                .iter()
                .flat_map(|(option, value)| std::iter::once(option.clone()).chain(value.clone()))
                .collect()
        };
        let joined = |options: &[(String, Option<String>)]| -> Vec<String> {
            options
                .iter()
                .map(|(option, value)| {
                    value
                        .as_ref()
                        .map_or_else(|| option.clone(), |value| format!("{option}={value}"))
                })
                .collect()
        };
        let reversed: Vec<(String, Option<String>)> = options.iter().rev().cloned().collect();
        let cases: Vec<(&str, Vec<String>)> = vec![
            (
                "the options in the reverse order, a value apart from its option, the page size and the cursor apart from their options",
                [
                    words.clone(),
                    apart(&reversed),
                    vec![
                        "--limit".into(),
                        "1".into(),
                        "--cursor".into(),
                        cursor.clone(),
                    ],
                ]
                .concat(),
            ),
            (
                "each option as --name=value, the cursor first",
                [
                    words.clone(),
                    vec![format!("--cursor={cursor}")],
                    joined(&options),
                    vec!["--limit=1".into()],
                ]
                .concat(),
            ),
            (
                "the cursor and the page size between the options",
                [
                    words,
                    joined(&reversed[..1]),
                    vec![format!("--cursor={cursor}"), "--limit=1".into()],
                    joined(&reversed[1..]),
                ]
                .concat(),
            ),
        ];
        for (what, call) in cases {
            let out = json(&run(repo.path(), &call, &[]));
            assert_eq!(out["ok"], true, "{name}: {what}: {call:?}: {out}");
            assert_eq!(
                place(&out),
                place(&straight),
                "{name}: {what}: the same place"
            );
        }
    }
}

/// A repository in a directory called `-dash` under a new parent, with three subjects; the calls run in the parent.
fn dash_repo() -> TempDir {
    let parent = TempDir::new().unwrap();
    let repo = parent.path().join("-dash");
    std::fs::create_dir(&repo).unwrap();
    ok(&repo, &["init", "--no-harness"]);
    for subject in ["demo", "demo-two", "demo-three"] {
        ok(
            &repo,
            &[
                "subjects",
                "create",
                "--id",
                subject,
                "--domain",
                "dev",
                "--title",
                &format!("Title {subject}"),
            ],
        );
    }
    parent
}

#[test]
fn atip_canoncursor_17_a_next_page_has_one_cursor_and_a_value_that_starts_with_a_dash_stays_part_of_its_option()
 {
    let repo = fixture();
    let mut continued = 0;
    for (name, args) in listings() {
        // Walk the pages by the call each one names: from the second on, the call that was run carried a cursor of its own.
        let (first, mut call) = first_page(repo.path(), &args, &["--limit", "1"], &[]);
        let mut previous = first["meta"]["page"]["nextCursor"]
            .as_str()
            .unwrap()
            .to_string();
        loop {
            let page = json(&run(repo.path(), &call, &[]));
            assert_eq!(page["ok"], true, "{name}: {page}");
            if page["meta"]["page"].get("nextCursor").is_none() {
                break;
            }
            assert!(
                page["meta"]["next"][0].is_object(),
                "a page with a cursor names its next call"
            );
            let next: Vec<String> = step::argv(&page["meta"]["next"][0]);
            let cursors: Vec<&String> = next
                .iter()
                .filter(|word| word.starts_with("--cursor"))
                .collect();
            assert_eq!(
                cursors.len(),
                1,
                "{name}: the cursor that was run is replaced, not kept: {next:?}"
            );
            assert_eq!(
                cursor_of(&next),
                page["meta"]["page"]["nextCursor"].as_str().unwrap(),
                "{name}"
            );
            assert_ne!(
                cursor_of(&next),
                previous,
                "{name}: the new cursor, not the one that was run"
            );
            previous = cursor_of(&next);
            continued += 1;
            call = next;
        }
    }
    assert!(
        continued >= 3,
        "three listings have a third page: {continued}"
    );
    // A value that starts with a dash is written as one word with its option, so that it is not read as an option of its own.
    let parent = dash_repo();
    let first = json(&canon(
        parent.path(),
        &[
            "query",
            "--kind",
            "subject",
            "--limit",
            "1",
            "--repo=-dash",
            "--json",
        ],
    ));
    assert_eq!(first["ok"], true, "{first}");
    let next: Vec<String> = step::argv(&first["meta"]["next"][0]);
    assert_eq!(stepped(&next).document["repo"], "-dash", "{next:?}");
    assert!(
        next.iter()
            .all(|word| !word.starts_with('-') || word.starts_with("--")),
        "no word is a bare value that starts with a dash: {next:?}"
    );
    assert!(
        next[1..]
            .iter()
            .all(|word| word.starts_with("--") && (word.contains('=') || word == "--json")),
        "every word after the command is an option, with its value inside: {next:?}"
    );
    let second = json(&run(parent.path(), &next, &[]));
    assert_eq!(second["ok"], true, "the call as it is runs: {second}");
    assert_eq!(second["meta"]["page"]["returned"], 1);
}
