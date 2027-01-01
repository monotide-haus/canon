//! T16 — `--input <JSON|FILE|->` (0.28 D7): one JSON document, or a batch of
//! them, runs a leaf exactly as its flags would. Every test drives the built
//! `canon` binary; none reads source text or help text.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::LazyLock;

use serde_json::{Value, json};
use tempfile::TempDir;

// ---------------------------------------------------------------- harness

fn canon(dir: &Path, home: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    let mut child = hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env("CANON_ACTOR", "input-test")
        .env_remove("CANON_ROLE")
        .env("HOME", home)
        .env(
            "CANON_SKILLS_SOURCE",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../canon/skills"),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn canon");
    let mut pipe = child.stdin.take().expect("stdin");
    if let Some(text) = stdin {
        pipe.write_all(text.as_bytes()).expect("write stdin");
    }
    drop(pipe);
    child.wait_with_output().expect("canon runs")
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn ok(dir: &Path, home: &Path, args: &[&str]) {
    let out = canon(dir, home, args, None);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repo with the story the examples tell: subject `demo`, change `add-login`, scenario
/// `auth.login.01` (and `auth.login.02` when `second`), finding 1.
fn fixture(home: &Path, second: bool) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    // The records bind a revision, so the story lives in a git work tree with one commit.
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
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
    ok(repo, home, &["init", "--no-harness"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "fixture"]);
    ok(
        repo,
        home,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        repo,
        home,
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
        home,
        &[
            "features",
            "create",
            "--id",
            "auth.login",
            "--title",
            "Login",
        ],
    );
    let feature = ".canon/specs/kind=feature/area=auth/login.feature";
    ok(
        repo,
        home,
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.01",
            "--title",
            "Sign in",
            "--feature",
            feature,
        ],
    );
    if second {
        ok(
            repo,
            home,
            &[
                "scenarios",
                "create",
                "--id",
                "auth.login.02",
                "--title",
                "Sign out",
                "--feature",
                feature,
            ],
        );
    }
    ok(repo, home, &["inventory", "sync"]);
    ok(
        repo,
        home,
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

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// `text` with every RFC 3339 timestamp, ULID and lower-case hex digest (8, 12 or 40 and more characters as a whole word, with a digit
/// or without: `cfcaaadc` and `abcdefab` are digests too) replaced, so two runs that minted different times and ids compare equal when
/// they wrote the same thing. Masking only widens what is replaced; two different contents stay different.
fn normalized(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let is_ulid = |c: char| c.is_ascii_digit() || c.is_ascii_uppercase();
    let mut i = 0;
    while i < chars.len() {
        let rest = &chars[i..];
        // 2030-01-01T00:00:00(.fff)Z, also with a `+hh:mm` offset
        let stamp = rest.len() >= 19
            && rest[..4].iter().all(char::is_ascii_digit)
            && rest[4] == '-'
            && rest[10] == 'T'
            && rest[13] == ':';
        if stamp {
            let mut j = 19;
            while j < rest.len()
                && (rest[j].is_ascii_digit() || matches!(rest[j], '.' | 'Z' | '+' | ':' | '-'))
            {
                j += 1;
            }
            out.push_str("<time>");
            i += j;
            continue;
        }
        let word = rest
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        let boundary = i == 0 || !chars[i - 1].is_ascii_alphanumeric();
        // the time in the name of an evidence file: `20261224t092754153z`
        if boundary
            && word == 19
            && rest[8] == 't'
            && rest[18] == 'z'
            && rest[..19].iter().filter(|c| c.is_ascii_digit()).count() == 17
        {
            out.push_str("<time>");
            i += 19;
            continue;
        }
        if boundary
            && word == 26
            && rest[0] == '0'
            && (rest[..26].iter().all(|c| is_ulid(*c))
                || rest[..26]
                    .iter()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase()))
        {
            out.push_str("<ulid>");
            i += 26;
            continue;
        }
        if boundary
            && (word >= 40 || word == 12 || word == 8)
            && rest[..word]
                .iter()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            out.push_str("<hex>");
            i += word;
            continue;
        }
        if boundary && rest.iter().take_while(|c| c.is_ascii_digit()).count() >= 10 {
            out.push_str("<n>");
            i += rest.iter().take_while(|c| c.is_ascii_digit()).count();
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Every file of the repo (not `.git`) by relative path, the repo's own path in the text replaced.
fn tree(root: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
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
            // the git directory, the progress store's SQLite files (page-level state, never records) and the derived index of
            // the records, which holds the times of their files
            if rel == ".git"
                || rel.starts_with(".canon/progress.db")
                || records::is_derived_index(&path)
            {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let body = std::fs::read(&path)
                    .map_or_default(|b| String::from_utf8_lossy(&b).into_owned());
                out.insert(rel, body.replace(root.to_string_lossy().as_ref(), "<repo>"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// [`tree`] with the timestamps, ids and digests of two runs made alike.
fn normalized_tree(root: &Path) -> BTreeMap<String, String> {
    normalize_tree(tree(root))
}

/// A tree's names and bodies with [`normalized`] applied.
fn normalize_tree(raw: BTreeMap<String, String>) -> BTreeMap<String, String> {
    raw.into_iter()
        .map(|(path, body)| (normalized(&path), normalized(&body)))
        .collect()
}

/// The names whose normalized file differs between two trees, in either tree.
fn tree_differences<'a>(
    a: &'a BTreeMap<String, String>,
    b: &'a BTreeMap<String, String>,
) -> Vec<&'a String> {
    a.keys()
        .chain(b.keys())
        .filter(|k| a.get(*k) != b.get(*k))
        .collect()
}

fn scratch_copy(base: &Path) -> (TempDir, PathBuf) {
    let scratch = TempDir::new().unwrap();
    let repo = scratch.path().join("repo");
    copy_dir(base, &repo);
    (scratch, repo)
}

/// The `--schemas` answer of the operation `id` from the in-memory spec: the `schemas` its outputs and `Input` name.
fn spec_command(id: &str) -> Value {
    canon_cli::spec::operation_schemas(&canon_cli::spec::generate(), id)
        .unwrap_or_else(|| panic!("no schemas answer for `{id}`"))
        .clone()
}

/// The report name an output of an operation document refers to (`#/schemas/FindingCloseReport`).
fn report_of(output: &Value) -> String {
    output["schemaRef"]
        .as_str()
        .and_then(|reference| reference.strip_prefix("#/schemas/"))
        .unwrap_or_else(|| panic!("an output names a #/schemas ref: {output}"))
        .to_string()
}

/// A validator of the schema `name` of the `--schemas` answer `doc`: its `$ref`s resolve inside the answer, and the contract's schemas by `$id`.
fn schema_validator(doc: &Value, name: &str) -> jsonschema::Validator {
    atip::schema::compile(
        &serde_json::json!({ "$ref": format!("#/schemas/{name}"), "schemas": doc["schemas"] }),
    )
    .unwrap_or_else(|e| panic!("`{name}` does not compile: {e}"))
}

/// `instance` against the schema `name` of the `--schemas` answer `doc`.
fn validates(doc: &Value, name: &str, instance: &Value) {
    assert!(
        doc["schemas"].get(name).is_some(),
        "`{}` has no schema `{name}`",
        doc["operation"]
    );
    let validator = schema_validator(doc, name);
    let problems: Vec<String> = validator
        .iter_errors(instance)
        .map(|e| format!("{e} at {}", e.instance_path()))
        .collect();
    assert!(problems.is_empty(), "{name}: {problems:?}\n{instance}");
}

/// The document of an operation, from the binary.
fn node(dir: &Path, home: &Path, leaf: &str) -> Value {
    json_of(&canon(dir, home, &["schema", leaf, "--json"], None))["data"].clone()
}

fn write_leaves(dir: &Path, home: &Path) -> Vec<String> {
    let listing = json_of(&canon(dir, home, &["schema", "--json"], None));
    listing["data"]["operations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["effect"] != "read")
        .map(|c| c["operation"].as_str().unwrap().to_string())
        .collect()
}

/// What `canon schema` answers, read in this process: the spec the generator writes (`canon_cli::spec::generate`). A test that only reads a declaration
/// reads it here and does not start the binary for it (0.42 `canon-0-42-test-cost`).
static DECLARED: LazyLock<Value> = LazyLock::new(canon_cli::spec::generate);

/// The document of an operation, as `canon schema <id> --json` prints it in `data`.
fn declared_node(leaf: &str) -> Value {
    canon_cli::spec::operation(&DECLARED, leaf)
        .unwrap_or_else(|| panic!("no operation `{leaf}`"))
        .clone()
}

/// The `--schemas` answer of an operation, as `canon schema <id> --schemas --json` prints it in `data`.
fn declared_schemas(leaf: &str) -> Value {
    let answer = canon_cli::spec::operation_schemas(&DECLARED, leaf)
        .unwrap_or_else(|| panic!("no schemas answer for `{leaf}`"))
        .clone();
    assert_eq!(answer["kind"], "schemas", "{leaf}");
    answer
}

/// The operations that write, from the tree `canon schema --json` prints.
fn declared_write_leaves() -> Vec<String> {
    canon_cli::spec::tree(&DECLARED).expect("tree")["operations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["effect"] != "read")
        .map(|c| c["operation"].as_str().unwrap().to_string())
        .collect()
}

// ---------------------------------------------------------------- the spec

#[test]
fn every_writing_leaf_takes_input_and_batch_where_a_batch_is_accepted() {
    let mut writers = 0;
    for command in canon_cli::spec::tree(&DECLARED).expect("tree")["operations"]
        .as_array()
        .unwrap()
    {
        let leaf = command["operation"].as_str().unwrap();
        let detail = declared_node(leaf);
        let writes = detail["effect"] != "read";
        assert!(
            detail["input"].is_object(),
            "`{leaf}`: every operation states its input bound"
        );
        assert!(
            detail["input"].get("option").is_none()
                && detail["input"].get("schemaRef").is_none()
                && detail["input"].get("example").is_none(),
            "`{leaf}`: the input names neither the option nor the schemaRef nor an example"
        );
        assert!(
            detail["input"]["maxBytes"].as_u64().is_some_and(|n| n > 0),
            "{leaf}: the input bound is positive"
        );
        if !writes {
            assert!(
                detail["input"].get("batch").is_none(),
                "`{leaf}`: a read takes no batch"
            );
            continue;
        }
        writers += 1;
        let input = &detail["input"];
        let answer = declared_schemas(leaf);
        validates(&answer, "Input", &detail["examples"][0]);
        // The batch variant is declared exactly where a batch is accepted.
        let outputs = detail["outputs"].as_array().unwrap();
        let batch: Vec<&Value> = outputs.iter().filter(|o| o["batch"] == true).collect();
        let destructive = detail["effect"] == "destructive";
        // `dashboard` serves until stopped; `login` reads one token from stdin, and `logout` names one server.
        // `findings settle` and `workflows retire` (0.62) commit the one plan their preview showed.
        let single = leaf == "dashboard"
            || ["findings.settle", "login", "logout", "workflows.retire"].contains(&leaf);
        assert_eq!(input["batch"] == true, !(destructive || single), "{leaf}");
        assert_eq!(
            batch.len(),
            usize::from(!(destructive || single)),
            "{leaf}: {outputs:?}"
        );
        for variant in batch {
            let report = report_of(variant);
            assert!(
                report.starts_with("Batch") && report.ends_with("Report"),
                "{report}"
            );
            assert_eq!(variant["schemaVersion"], "2.1");
            assert_eq!(
                answer["schemas"]["BatchItem"]["properties"]["error"]["$ref"],
                "https://atip.chorok.dev/2/error.schema.json",
                "{leaf}: failed items use the ATIP error schema"
            );
            assert!(
                answer["schemas"].get(&report).is_some(),
                "{report} is published"
            );
        }
    }
    assert!(
        writers > 0,
        "every operation whose effect is write or destructive"
    );
    assert_eq!(declared_write_leaves().len(), writers);
}

/// The first example of every writing operation is one valid document of its `Input` schema.
#[test]
fn the_published_examples_are_valid_input_documents() {
    let mut seen = 0;
    for leaf in declared_write_leaves() {
        let detail = declared_node(&leaf);
        validates(&declared_schemas(&leaf), "Input", &detail["examples"][0]);
        assert!(
            detail["examples"][0].is_object(),
            "`{leaf}`: the example is one document, not a batch"
        );
        seen += 1;
    }
    assert!(seen > 0);
}

// ---------------------------------------------------------------- the example documents equal the flags

/// Leaves with no run to compare: a server that never returns.
const NOT_RUN: &[&str] = &["dashboard"];

#[test]
fn every_spec_example_document_writes_what_its_flags_write() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path(), false);
    let leaves: Vec<String> = write_leaves(base.path(), home.path())
        .into_iter()
        .filter(|leaf| !NOT_RUN.contains(&leaf.as_str()))
        .collect();
    // One thread per slice of leaves; each leaf runs its four variants at its own path, so a
    // record that embeds its repo path still matches across the variants of that leaf.
    let threads = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .min(8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let problems = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(leaf) = leaves.get(i) else { break };
                    let found = example_problems(leaf, base.path(), home.path());
                    problems.lock().unwrap().extend(found);
                }
            });
        }
    });
    let mut problems = problems.into_inner().unwrap();
    problems.sort();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The call of `leaf` with its example's arguments as flags: an operand by its position, a flag by its kebab-case name, a repeated flag once per value.
fn flags_of(leaf: &str, example: &serde_json::Map<String, Value>) -> Vec<String> {
    let catalog = &canon_cli::spec::projection().catalog;
    let arguments = catalog.full_arguments(catalog.operation(leaf).expect("an operation"));
    let text = |value: &Value| {
        value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_string)
    };
    let mut operands: Vec<(u64, Vec<String>)> = Vec::new();
    let mut flags: Vec<String> = Vec::new();
    for (name, value) in example {
        let flag = format!(
            "--{}",
            name.chars()
                .flat_map(|c| if c.is_ascii_uppercase() {
                    vec!['-', c.to_ascii_lowercase()]
                } else {
                    vec![c]
                })
                .collect::<String>()
        );
        if let Some(position) = arguments
            .iter()
            .find(|a| a["name"] == name.as_str())
            .and_then(|a| a["cli"]["position"].as_u64())
        {
            let values = value.as_array().map_or_else(
                || vec![text(value)],
                |items| items.iter().map(text).collect(),
            );
            operands.push((position, values));
        } else if let Some(items) = value.as_array() {
            for item in items {
                flags.extend([flag.clone(), text(item)]);
            }
        } else if value == &Value::Bool(true) {
            flags.push(flag);
        } else if value != &Value::Bool(false) {
            flags.extend([flag, text(value)]);
        }
    }
    operands.sort();
    let mut argv: Vec<String> = leaf.split('.').map(str::to_string).collect();
    argv.extend(operands.into_iter().flat_map(|(_, words)| words));
    argv.extend(flags);
    argv
}

/// What differs between running `leaf`'s spec example as flags and as its `--input` document.
fn example_problems(leaf: &str, base: &Path, home: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let work = TempDir::new().unwrap();
    let detail = node(base, home, leaf);
    let document = detail["examples"][0].to_string();
    let mut flags = flags_of(
        leaf,
        detail["examples"][0]
            .as_object()
            .expect("an example is one document"),
    );
    flags.push("--json".to_string());
    let words: Vec<String> = leaf.split('.').map(str::to_string).collect();

    // The example run on its own copy of the repo; `how` says how its arguments arrive.
    let run = |how: How| -> (Option<i32>, Value, BTreeMap<String, String>) {
        let repo = work.path().join("repo");
        let _ = std::fs::remove_dir_all(&repo);
        if leaf == "init" {
            std::fs::create_dir_all(&repo).unwrap();
        } else {
            copy_dir(base, &repo);
        }
        let own_home = TempDir::new().unwrap();
        let doc_file = work.path().join("doc.json");
        std::fs::write(&doc_file, &document).unwrap();
        let (argv, stdin): (Vec<String>, Option<&str>) = match how {
            How::Flags => (flags.clone(), None),
            How::Inline => (
                [
                    words.clone(),
                    vec!["--input".into(), document.clone(), "--json".into()],
                ]
                .concat(),
                None,
            ),
            How::File => (
                [
                    words.clone(),
                    vec![
                        "--input".into(),
                        doc_file.to_string_lossy().into_owned(),
                        "--json".into(),
                    ],
                ]
                .concat(),
                None,
            ),
            How::Stdin => (
                [
                    words.clone(),
                    vec!["--input".into(), "-".into(), "--json".into()],
                ]
                .concat(),
                Some(document.as_str()),
            ),
        };
        let out = canon(
            &repo,
            own_home.path(),
            &argv.iter().map(String::as_str).collect::<Vec<_>>(),
            stdin,
        );
        (
            out.status.code(),
            serde_json::from_slice(&out.stdout).unwrap_or(Value::Null),
            normalized_tree(&repo),
        )
    };

    let by_flags = run(How::Flags);
    let inline = run(How::Inline);
    let by_file = run(How::File);
    let by_stdin = run(How::Stdin);
    for (how, got) in [
        ("inline", &inline),
        ("file", &by_file),
        ("stdin", &by_stdin),
    ] {
        let code = |r: &(Option<i32>, Value, BTreeMap<String, String>)| {
            r.1["error"]["code"].as_str().unwrap_or("").to_string()
        };
        if got.0 != by_flags.0 || code(got) != code(&by_flags) || got.1["ok"] != by_flags.1["ok"] {
            problems.push(format!(
                "{leaf}: --input {how} exited {:?} ({}), the flags {:?} ({})",
                got.0,
                code(got),
                by_flags.0,
                code(&by_flags)
            ));
        } else if !tree_differences(&got.2, &by_flags.2).is_empty() {
            let differing = tree_differences(&got.2, &by_flags.2);
            problems.push(format!(
                "{leaf}: --input {how} wrote different records than the flags: {differing:?}"
            ));
        }
    }
    problems
}

#[derive(Clone, Copy)]
enum How {
    Flags,
    Inline,
    File,
    Stdin,
}

// ---------------------------------------------------------------- framing

fn init_repo(home: &Path) -> TempDir {
    let dir = TempDir::new().unwrap();
    ok(dir.path(), home, &["init", "--no-harness"]);
    dir
}

fn subjects(repo: &Path) -> Vec<String> {
    let mut found: Vec<String> = tree(repo)
        .into_iter()
        .filter(|(k, _)| k.contains("kind=subject"))
        .map(|(k, _)| k)
        .collect();
    found.sort();
    found
}

#[test]
fn an_object_is_one_invocation_and_an_array_or_ndjson_is_a_batch() {
    let home = TempDir::new().unwrap();
    let dir = init_repo(home.path());
    let repo = dir.path();

    // an object: the ordinary report
    let out = canon(
        repo,
        home.path(),
        &[
            "subjects",
            "create",
            "--input",
            r#"{"id":"alpha","domain":"dev","title":"Alpha"}"#,
            "--json",
        ],
        None,
    );
    assert_eq!(out.status.code(), Some(0));
    let body = json_of(&out);
    assert_eq!(body["data"]["id"], "alpha", "{body}");
    assert!(body["data"].get("items").is_none());
    assert_eq!(body["meta"]["operation"], "subjects.create");

    // an array, even with one element: the batch report
    let out = canon(
        repo,
        home.path(),
        &[
            "subjects",
            "create",
            "--input",
            r#"[{"id":"beta","domain":"dev","title":"Beta"}]"#,
            "--json",
        ],
        None,
    );
    assert_eq!(out.status.code(), Some(0));
    let body = json_of(&out);
    assert_eq!(body["data"]["items"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(
        (
            body["data"]["items"][0]["index"].as_u64(),
            body["data"]["items"][0]["status"].as_str()
        ),
        (Some(0), Some("written"))
    );
    assert_eq!(
        body["meta"]["operation"], "subjects.create",
        "the batch keeps the leaf id"
    );
    validates(
        &spec_command("subjects.create"),
        "BatchSubjectNewReport",
        &body["data"],
    );

    // NDJSON in a file: blank lines skipped (a `#` line is not a comment: see atip_inputorder_02)
    std::fs::write(repo.join("batch.ndjson"), "\n{\"id\":\"gamma\",\"domain\":\"dev\",\"title\":\"Gamma\"}\n\n{\"id\":\"delta\",\"domain\":\"dev\",\"title\":\"Delta\"}\n").unwrap();
    let out = canon(
        repo,
        home.path(),
        &["subjects", "create", "--input", "batch.ndjson", "--json"],
        None,
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let body = json_of(&out);
    assert_eq!(
        body["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["status"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["written", "written"]
    );
    validates(
        &spec_command("subjects.create"),
        "BatchSubjectNewReport",
        &body["data"],
    );

    // NDJSON on stdin
    let out = canon(
        repo,
        home.path(),
        &["subjects", "create", "--input", "-", "--json"],
        Some(
            "{\"id\":\"epsilon\",\"domain\":\"dev\",\"title\":\"E\"}\n{\"id\":\"zeta\",\"domain\":\"dev\",\"title\":\"Z\"}\n",
        ),
    );
    assert_eq!(json_of(&out)["data"]["items"].as_array().unwrap().len(), 2);

    // a file holding one object is one JSON value: the ordinary report
    std::fs::write(
        repo.join("one.json"),
        "{\"id\":\"eta\",\"domain\":\"dev\",\"title\":\"Eta\"}\n",
    )
    .unwrap();
    let body = json_of(&canon(
        repo,
        home.path(),
        &["subjects", "create", "--input", "one.json", "--json"],
        None,
    ));
    assert_eq!(body["data"]["id"], "eta", "{body}");
    assert_eq!(subjects(repo).len(), 7);
}

#[test]
fn text_that_is_neither_one_json_value_nor_ndjson_is_input_invalid() {
    let home = TempDir::new().unwrap();
    let dir = init_repo(home.path());
    let repo = dir.path();
    std::fs::write(repo.join("bad.txt"), "this is not json\n").unwrap();
    std::fs::write(
        repo.join("half.ndjson"),
        "{\"id\":\"a\",\"domain\":\"dev\",\"title\":\"A\"}\nnot json\n",
    )
    .unwrap();
    std::fs::write(repo.join("empty.ndjson"), "\n  \n\n").unwrap();
    let before = tree(repo);
    for (what, args, stdin, expected) in [
        (
            "inline text that is not JSON",
            vec!["--input", "{not json"],
            None,
            "INPUT_INVALID",
        ),
        (
            "a file that is not JSON",
            vec!["--input", "bad.txt"],
            None,
            "INPUT_INVALID",
        ),
        (
            "an NDJSON file with a bad line",
            vec!["--input", "half.ndjson"],
            None,
            "INPUT_INVALID",
        ),
        (
            "an NDJSON file with no line",
            vec!["--input", "empty.ndjson"],
            None,
            "INPUT_INVALID",
        ),
        (
            "stdin that is not JSON",
            vec!["--input", "-"],
            Some("nope"),
            "INPUT_INVALID",
        ),
        (
            "an array whose element is not an object",
            vec!["--input", "[1]"],
            None,
            "INPUT_INVALID",
        ),
        (
            "a path that is no file",
            vec!["--input", "7"],
            None,
            "INPUT_INVALID",
        ),
    ] {
        let mut argv = vec!["subjects", "create"];
        argv.extend(args.iter().copied());
        argv.push("--json");
        let out = canon(repo, home.path(), &argv, stdin);
        let body = json_of(&out);
        assert_eq!(
            (out.status.code(), body["error"]["code"].as_str()),
            (Some(2), Some(expected)),
            "{what}: {body}"
        );
    }
    let after = tree(repo);
    let differing: Vec<&String> = after
        .keys()
        .chain(before.keys())
        .filter(|k| after.get(*k) != before.get(*k))
        .collect();
    assert!(
        differing.is_empty(),
        "a refused document writes nothing: {differing:?}"
    );
}

// ---------------------------------------------------------------- refusals

#[test]
fn unknown_keys_null_conflicts_and_the_flags_only_options_are_refused() {
    let home = TempDir::new().unwrap();
    let dir = init_repo(home.path());
    let repo = dir.path();
    let before = tree(repo);
    let run = |args: &[&str], stdin: Option<&str>| {
        let mut argv = vec!["subjects", "create"];
        argv.extend_from_slice(args);
        argv.push("--json");
        let out = canon(repo, home.path(), &argv, stdin);
        (out.status.code(), json_of(&out))
    };

    let (code, body) = run(
        &[
            "--input",
            r#"{"id":"a","domain":"dev","title":"A","titl":"x"}"#,
        ],
        None,
    );
    assert_eq!(code, Some(2));
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/titl")),
        "{body}"
    );
    let expected: Vec<&str> = body["error"]["expected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        expected.contains(&"title") && expected.contains(&"id") && expected.contains(&"repo"),
        "{expected:?}"
    );
    assert!(
        body["error"]["suggestions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s == "title"),
        "{body}"
    );

    // A plural of a valid key is still unknown; the error names the supplied key.
    let (code, body) = run(
        &[
            "--input",
            r#"{"id":"a","domain":"dev","title":"A","titles":"x"}"#,
        ],
        None,
    );
    assert_eq!(
        (code, body["error"]["code"].as_str()),
        (Some(2), Some("INPUT_INVALID")),
        "{body}"
    );
    assert_eq!(
        (
            body["error"]["field"].as_str(),
            body["error"]["reason"].as_str()
        ),
        (Some("/titles"), Some("UNKNOWN_ARGUMENT")),
        "{body}"
    );
    let out = canon(
        repo,
        home.path(),
        &[
            "findings",
            "create",
            "--input",
            r#"[{"change":"c","round":1,"seq":1,"severity":"note","actor":"a","summary":"s","scenarios":["a.b.01"]}]"#,
            "--json",
        ],
        None,
    );
    let body = json_of(&out);
    assert_eq!(
        (out.status.code(), body["error"]["code"].as_str()),
        (Some(2), Some("INPUT_INVALID")),
        "{body}"
    );
    assert_eq!(
        (
            body["error"]["field"].as_str(),
            body["error"]["reason"].as_str()
        ),
        (Some("/0/scenarios"), Some("UNKNOWN_ARGUMENT")),
        "{body}"
    );

    for key in ["json", "commit", "planDigest"] {
        let doc = format!(r#"{{"id":"a","domain":"dev","title":"A","{key}":"x"}}"#);
        let (code, body) = run(&["--input", &doc], None);
        assert_eq!(
            (
                code,
                body["error"]["code"].as_str(),
                body["error"]["field"].as_str()
            ),
            (
                Some(2),
                Some("INPUT_INVALID"),
                Some(format!("/{key}").as_str())
            ),
            "{key}: {body}"
        );
    }

    let (code, body) = run(
        &["--input", r#"{"id":"a","domain":"dev","title":null}"#],
        None,
    );
    assert_eq!(
        (
            code,
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some(2), Some("INPUT_INVALID"), Some("/title")),
        "{body}"
    );
    let (code, body) = run(
        &["--input", r#"{"id":"a","domain":"dev","title":["x"]}"#],
        None,
    );
    assert_eq!(
        (
            code,
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some(2), Some("INPUT_INVALID"), Some("/title")),
        "{body}"
    );
    let (code, body) = run(
        &[
            "--input",
            r#"{"id":"a","operands":"b","domain":"dev","title":"A"}"#,
        ],
        None,
    );
    assert_eq!(
        (
            code,
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some(2), Some("INPUT_INVALID"), Some("/operands")),
        "{body}"
    );

    // a flag and the same key: different is refused, equal is fine
    let (code, body) = run(
        &[
            "--title",
            "Other",
            "--input",
            r#"{"id":"a","domain":"dev","title":"A"}"#,
        ],
        None,
    );
    assert_eq!(
        (
            code,
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some(2), Some("INPUT_CONFLICT"), Some("/title")),
        "{body}"
    );
    let (code, body) = run(
        &[
            "--id",
            "a",
            "--input",
            r#"{"id":"b","domain":"dev","title":"A"}"#,
        ],
        None,
    );
    assert_eq!(
        (
            code,
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some(2), Some("INPUT_CONFLICT"), Some("/id")),
        "{body}"
    );
    assert_eq!(
        tree(repo),
        before,
        "every refusal leaves the tree unchanged"
    );
    let (code, body) = run(
        &[
            "--title",
            "A",
            "--id",
            "a",
            "--input",
            r#"{"id":"a","domain":"dev","title":"A"}"#,
        ],
        None,
    );
    assert_eq!(code, Some(0), "{body}");
    assert_eq!(body["data"]["id"], "a");

    // clap's own rules apply: a missing required option, pointed at its document key
    let (code, body) = run(&["--input", r#"{"id":"c","title":"C"}"#], None);
    assert_eq!(
        (
            code,
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some(2), Some("INPUT_INVALID"), Some("/domain")),
        "{body}"
    );
    // and so does a value set
    let out = canon(
        repo,
        home.path(),
        &[
            "findings",
            "create",
            "--input",
            r#"{"change":"add-login","round":1,"seq":1,"severity":"urgent","actor":"a","summary":"s"}"#,
            "--json",
        ],
        None,
    );
    let body = json_of(&out);
    assert_eq!(
        (
            out.status.code(),
            body["error"]["code"].as_str(),
            body["error"]["reason"].as_str(),
            body["error"]["field"].as_str()
        ),
        (
            Some(2),
            Some("INPUT_INVALID"),
            Some("INVALID_VALUE"),
            Some("/severity")
        ),
        "{body}"
    );
    assert!(
        body["error"]["expected"]
            .as_array()
            .is_some_and(|e| e.iter().any(|v| v == "blocker")),
        "{body}"
    );
}

#[test]
fn oversize_documents_are_refused_before_writing() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path(), false);
    let repo = base.path();
    let before = tree(repo);

    // over 8 MiB: refused from the file's size, before it is read
    let big = repo.join("big.ndjson");
    let line = format!(
        "{{\"id\":\"x\",\"domain\":\"dev\",\"title\":\"{}\"}}\n",
        "t".repeat(1000)
    );
    std::fs::write(&big, line.repeat(8 * 1024 * 1024 / line.len() + 2)).unwrap();
    let out = canon(
        repo,
        home.path(),
        &["subjects", "create", "--input", "big.ndjson", "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(
        (out.status.code(), body["error"]["code"].as_str()),
        (Some(2), Some("INPUT_TOO_LARGE")),
        "{body}"
    );
    std::fs::remove_file(&big).unwrap();
    // and the same from stdin
    let out = canon(
        repo,
        home.path(),
        &["subjects", "create", "--input", "-", "--json"],
        Some(&line.repeat(8 * 1024 * 1024 / line.len() + 2)),
    );
    assert_eq!(json_of(&out)["error"]["code"], "INPUT_TOO_LARGE");

    // more than 10 000 elements
    let many = format!("[{}]", vec!["{}"; 10_001].join(","));
    let out = canon(
        repo,
        home.path(),
        &["subjects", "create", "--input", &many, "--json"],
        None,
    );
    assert_eq!(
        (
            out.status.code(),
            json_of(&out)["error"]["code"].as_str().map(str::to_string)
        ),
        (Some(2), Some("INPUT_TOO_LARGE".to_string()))
    );
    let out = canon(
        repo,
        home.path(),
        &["subjects", "create", "--input", "-", "--json"],
        Some(&"{}\n".repeat(10_001)),
    );
    assert_eq!(json_of(&out)["error"]["code"], "INPUT_TOO_LARGE");
    assert_eq!(tree(repo), before);
}

#[test]
fn a_value_that_starts_with_a_dash_survives_and_is_never_parsed_as_a_flag() {
    let home = TempDir::new().unwrap();
    let dir = init_repo(home.path());
    let out = canon(
        dir.path(),
        home.path(),
        &[
            "subjects",
            "create",
            "--input",
            r#"{"id":"dashed","domain":"dev","title":"--no-such-flag -x"}"#,
            "--json",
        ],
        None,
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(0), "{body}");
    assert_eq!(body["data"]["title"], "--no-such-flag -x");
    // an operand that starts with a dash reaches the leaf's own grammar, not clap's flag parser
    let out = canon(
        dir.path(),
        home.path(),
        &[
            "subjects",
            "create",
            "--input",
            r#"{"id":"-dashed","domain":"dev","title":"T"}"#,
            "--json",
        ],
        None,
    );
    let body = json_of(&out);
    assert_eq!(body["error"]["field"], "/id", "{body}");
    assert!(body["error"].get("received").is_none(), "{body}");
}

// ---------------------------------------------------------------- batches

#[test]
fn one_invalid_element_writes_nothing_and_points_at_it() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path(), false);
    let repo = base.path();
    let before = tree(repo);
    let doc = json!([
        {"id": "auth.login.02", "title": "Sign out"},
        {"id": "auth.login.03", "title": "Locked out"},
        {"id": "auth.login.04", "lane": "behavior"},
    ])
    .to_string();
    let out = canon(
        repo,
        home.path(),
        &["scenarios", "create", "--input", &doc, "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(2), "{body}");
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/2/title")),
        "{body}"
    );
    assert_eq!(
        tree(repo),
        before,
        "nothing was written, not even the valid elements"
    );

    // an unknown key and a bad value of a leaf with a value set
    let doc = json!([{"change":"add-login","round":1,"seq":2,"severity":"note","actor":"a","summary":"s"},{"change":"add-login","round":1,"seq":3,"severity":"urgent","actor":"a","summary":"s"}]).to_string();
    let out = canon(
        repo,
        home.path(),
        &["findings", "create", "--input", &doc, "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(
        (out.status.code(), body["error"]["field"].as_str()),
        (Some(2), Some("/1/severity")),
        "{body}"
    );
    assert_eq!(tree(repo), before);

    // preflight reads no state, even for a leaf with a `--dry-run`: an element naming a change that does not exist fails when it runs,
    // after the element before it did its work (spec 11.11)
    let doc =
        json!([{"id": "demo", "change": "add-login"}, {"id": "demo", "change": "no-such-change"}])
            .to_string();
    let out = canon(
        repo,
        home.path(),
        &["subjects", "unadopt", "--input", &doc, "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(1), "{body}");
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some("BATCH_INCOMPLETE"), Some("/1")),
        "{body}"
    );
    assert_ne!(tree(repo), before, "element 0 ran before element 1 failed");
}

#[test]
fn a_batch_stops_at_the_first_write_failure_and_a_rerun_reports_unchanged() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path(), true);
    let repo = base.path();
    let element = |scenario: &str| json!({"scenario": scenario, "class": "test-run", "ref": "npm test", "role": "implementer"});
    // element 2 names a task no plan has: it passes clap and is refused when it runs
    let unknown_task = json!({"task": "no-such-change#1", "class": "test-run", "ref": "npm test", "role": "implementer"});
    let doc = json!([
        element("auth.login.01"),
        element("auth.login.02"),
        unknown_task,
        element("auth.login.01")
    ])
    .to_string();

    let out = canon(
        repo,
        home.path(),
        &["evidence", "add", "--input", &doc, "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(1), "{body}");
    assert_eq!(body["ok"], false);
    let statuses: Vec<&str> = body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["status"].as_str().unwrap())
        .collect();
    assert_eq!(
        statuses,
        ["written", "written", "failed", "skipped"],
        "{body}"
    );
    assert_eq!(
        body["data"]["items"][2]["error"]["code"], "TASK_NOT_FOUND",
        "the failed element keeps its own error: {body}"
    );
    assert_eq!(body["error"]["code"], "BATCH_INCOMPLETE", "{body}");
    assert_eq!(body["error"]["field"], "/2", "{body}");
    assert!(
        body["data"]["items"][0]["data"]["records"].is_array(),
        "{body}"
    );
    assert_eq!(body["meta"]["operation"], "evidence.add");
    validates(
        &spec_command("evidence.add"),
        "BatchEvidenceAddReport",
        &body["data"],
    );
    let written = tree(repo);

    // the same batch again: the two that landed are unchanged, the third fails again
    let out = canon(
        repo,
        home.path(),
        &["evidence", "add", "--input", &doc, "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(1), "{body}");
    let statuses: Vec<&str> = body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["status"].as_str().unwrap())
        .collect();
    assert_eq!(
        statuses,
        ["unchanged", "unchanged", "failed", "skipped"],
        "{body}"
    );
    assert_eq!(tree(repo), written, "a repeat writes nothing");
    validates(
        &spec_command("evidence.add"),
        "BatchEvidenceAddReport",
        &body["data"],
    );

    // without the failing element every element is written or unchanged: exit 0
    let ok_doc = json!([element("auth.login.01"), element("auth.login.02")]).to_string();
    let out = canon(
        repo,
        home.path(),
        &["evidence", "add", "--input", &ok_doc, "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(0), "{body}");
    assert!(
        body["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["status"] == "unchanged")
    );
    validates(
        &spec_command("evidence.add"),
        "BatchEvidenceAddReport",
        &body["data"],
    );
}

#[test]
fn a_batch_writes_what_the_same_calls_one_by_one_write() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path(), false);
    let (_batch_scratch, batch) = scratch_copy(base.path());
    let (_single_scratch, single) = scratch_copy(base.path());

    let ndjson = "\n{\"id\":\"auth.login.02\",\"title\":\"Wrong password\",\"subject\":\"demo\",\"lane\":\"behavior\",\"case\":\"failure\"}\n{\"id\":\"auth.session.01\",\"title\":\"Session expires\"}\n";
    let out = canon(
        &batch,
        home.path(),
        &["scenarios", "create", "--input", "-", "--json"],
        Some(ndjson),
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(0), "{body}");
    assert_eq!(body["data"]["items"].as_array().unwrap().len(), 2);
    validates(
        &spec_command("scenarios.create"),
        "BatchScenarioNewReport",
        &body["data"],
    );

    ok(
        &single,
        home.path(),
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.02",
            "--title",
            "Wrong password",
            "--subject",
            "demo",
            "--lane",
            "behavior",
            "--case",
            "failure",
        ],
    );
    ok(
        &single,
        home.path(),
        &[
            "scenarios",
            "create",
            "--id",
            "auth.session.01",
            "--title",
            "Session expires",
        ],
    );
    assert_eq!(normalized_tree(&batch), normalized_tree(&single));

    // a scenario id that exists is a write failure, not a validation failure: earlier elements stay
    let doc = json!([{"id": "auth.login.03", "title": "Third"}, {"id": "auth.login.01", "title": "Again"}, {"id": "auth.login.04", "title": "Fourth"}]).to_string();
    let out = canon(
        &batch,
        home.path(),
        &["scenarios", "create", "--input", &doc, "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(1), "{body}");
    let statuses: Vec<&str> = body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["written", "failed", "skipped"], "{body}");
    assert_eq!(body["error"]["code"], "BATCH_INCOMPLETE", "{body}");
    assert_eq!(body["error"]["field"], "/1", "{body}");
    assert_eq!(
        body["data"]["items"][1]["error"]["code"], "SCENARIO_TAG_EXISTS",
        "the failed element keeps its own error: {body}"
    );
    assert_eq!(
        body["data"]["items"][1]["error"]["field"], "/1/id",
        "{body}"
    );
    let feature =
        std::fs::read_to_string(batch.join(".canon/specs/kind=feature/area=auth/login.feature"))
            .unwrap();
    assert!(
        feature.contains("auth.login.03") && !feature.contains("auth.login.04"),
        "{feature}"
    );
}

#[test]
fn flags_on_the_command_line_apply_to_every_element() {
    let home = TempDir::new().unwrap();
    let dir = init_repo(home.path());
    let repo = dir.path();
    // `--dry-run` on the command line makes the whole batch a preview
    let before = tree(repo);
    let out = canon(
        repo,
        home.path(),
        &[
            "inventory",
            "sync",
            "--dry-run",
            "--input",
            r"[{}]",
            "--json",
        ],
        None,
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(0), "{body}");
    assert_eq!(body["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(tree(repo), before);
}

// ---------------------------------------------------------------- destructive leaves

#[test]
fn the_destructive_leaves_take_one_object_and_never_a_commit() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path(), false);
    let repo = base.path();
    let before = tree(repo);
    for leaf in ["purge", "artifacts prune", "migrate", "ledger compact"] {
        let words: Vec<&str> = leaf.split(' ').collect();
        let doc_args = |doc: &str| -> Vec<String> {
            let mut argv: Vec<String> =
                words.iter().map(std::string::ToString::to_string).collect();
            argv.extend(["--input".to_string(), doc.to_string(), "--json".to_string()]);
            argv
        };
        for doc in ["[{}]", "{}\n{}"] {
            let argv = doc_args(doc);
            let out = canon(
                repo,
                home.path(),
                &argv.iter().map(String::as_str).collect::<Vec<_>>(),
                None,
            );
            let body = json_of(&out);
            // `{}\n{}` is not one JSON value inline: it is invalid there, a batch only from a file
            assert_eq!(
                (out.status.code(), body["error"]["code"].as_str()),
                (Some(2), Some("INPUT_INVALID")),
                "{leaf} {doc}: {body}"
            );
        }
        std::fs::write(repo.join("two.ndjson"), "{}\n{}\n").unwrap();
        let out = canon(
            repo,
            home.path(),
            &[words.as_slice(), &["--input", "two.ndjson", "--json"]].concat(),
            None,
        );
        assert_eq!(
            (
                out.status.code(),
                json_of(&out)["error"]["code"].as_str().map(str::to_string)
            ),
            (Some(2), Some("INPUT_INVALID".to_string())),
            "{leaf}"
        );
        std::fs::remove_file(repo.join("two.ndjson")).unwrap();

        for key in ["commit", "planDigest"] {
            let doc = format!(r#"{{"{key}":"x"}}"#);
            let argv = doc_args(&doc);
            let out = canon(
                repo,
                home.path(),
                &argv.iter().map(String::as_str).collect::<Vec<_>>(),
                None,
            );
            let body = json_of(&out);
            assert_eq!(
                (
                    out.status.code(),
                    body["error"]["code"].as_str(),
                    body["error"]["field"].as_str()
                ),
                (
                    Some(2),
                    Some("INPUT_INVALID"),
                    Some(format!("/{key}").as_str())
                ),
                "{leaf} {key}: {body}"
            );
        }
    }
    assert_eq!(tree(repo), before);

    // one object is a run like the flags: the bare destructive run previews
    let doc = json!({"kind": "run", "before": "2020-01-01T00:00:00Z"}).to_string();
    let out = canon(
        repo,
        home.path(),
        &["purge", "--input", &doc, "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(0), "{body}");
    assert_eq!(body["data"]["committed"], false);
    assert!(body["data"]["planDigest"].is_string());
    assert!(body["data"].get("items").is_none());
}

#[test]
fn removed_scenario_new_from_names_input() {
    let home = TempDir::new().unwrap();
    let dir = init_repo(home.path());
    let out = canon(
        dir.path(),
        home.path(),
        &["scenarios", "create", "--from", "x.ndjson", "--json"],
        None,
    );
    let body = json_of(&out);
    assert_eq!(
        (out.status.code(), body["error"]["code"].as_str()),
        (Some(2), Some("INPUT_INVALID")),
        "{body}"
    );
    assert_eq!(body["error"]["field"], "/from", "{body}");
    assert!(
        body["error"]["hint"]["text"]
            .as_str()
            .unwrap()
            .contains("--input"),
        "{body}"
    );
}

// ---------------------------------------------------------------- the masking of values that differ between two runs

/// One file as a tree of one file: `(name, body)`.
fn one_file(name: &str, body: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(name.to_string(), body.to_string())])
}

/// Two runs' records compare equal exactly when they differ only in a time, a ULID or a digest, whatever letters the digest happens to
/// hold: `cfcaaadc` and `abcdefab` have no digit and are masked like `1a2b3c4d`. A different content stays different.
#[test]
fn a_digest_is_masked_whether_or_not_it_holds_a_digit_and_a_different_content_is_not() {
    // (first run's file, second run's file, whether the two runs wrote the same thing)
    type Row<'a> = ((&'a str, &'a str), (&'a str, &'a str), bool);
    let table: &[Row] = &[
        // all-letter digests in the name and in the body
        (
            (
                "kind=change/add-login_cfcaaadc.json",
                r#"{"digest":"cfcaaadc"}"#,
            ),
            (
                "kind=change/add-login_abcdefab.json",
                r#"{"digest":"abcdefab"}"#,
            ),
            true,
        ),
        // a digest with digits against one without
        (
            (
                "kind=change/add-login_cfcaaadc.json",
                r#"{"digest":"cfcaaadc"}"#,
            ),
            (
                "kind=change/add-login_1a2b3c4d.json",
                r#"{"digest":"1a2b3c4d"}"#,
            ),
            true,
        ),
        // the 12-character and 40-character digests, with and without digits
        (
            ("a.json", r#"{"d":"abcdefabcdef"}"#),
            ("a.json", r#"{"d":"0123456789ab"}"#),
            true,
        ),
        (
            ("a.json", &format!(r#"{{"d":"{}"}}"#, "a".repeat(40))),
            ("a.json", &format!(r#"{{"d":"{}"}}"#, "f1".repeat(20))),
            true,
        ),
        // a time and a ULID still mask
        (
            (
                "a.json",
                r#"{"at":"2030-01-01T00:00:00Z","id":"01ARZ3NDEKTSV4RRFFQ69G5FAV"}"#,
            ),
            (
                "a.json",
                r#"{"at":"2031-02-02T10:11:12.5Z","id":"01BX5ZZKBKACTAV9WEVGEMMVRY"}"#,
            ),
            true,
        ),
        // two runs that write different content differ, digests or not
        (
            ("a_cfcaaadc.json", r#"{"title":"one","digest":"cfcaaadc"}"#),
            ("a_abcdefab.json", r#"{"title":"two","digest":"abcdefab"}"#),
            false,
        ),
        // a different name differs
        (("a_cfcaaadc.json", "{}"), ("b_cfcaaadc.json", "{}"), false),
        // a word that is not a digest is not masked: one letter outside a-f, a 9-character run, an upper-case run
        (
            ("a.json", r#"{"d":"cfcaaadz"}"#),
            ("a.json", r#"{"d":"abcdefab"}"#),
            false,
        ),
        (
            ("a.json", r#"{"d":"abcdefabc"}"#),
            ("a.json", r#"{"d":"cfcaaadcb"}"#),
            false,
        ),
        (
            ("a.json", r#"{"d":"ABCDEFAB"}"#),
            ("a.json", r#"{"d":"CFCAAADC"}"#),
            false,
        ),
        // a file in only one run differs
        (("a_cfcaaadc.json", "{}"), ("b.json", "{}"), false),
    ];
    for ((first_name, first_body), (second_name, second_body), same) in table {
        let (first, second) = (
            normalize_tree(one_file(first_name, first_body)),
            normalize_tree(one_file(second_name, second_body)),
        );
        assert_eq!(
            tree_differences(&first, &second).is_empty(),
            *same,
            "{first_name} {first_body} against {second_name} {second_body}"
        );
    }
    assert_eq!(normalized("x_cfcaaadc.json abcdefab"), "x_<hex>.json <hex>");
}
