//! 0.52 F2 (#176, ATIP-0006@2.0 1.1): a refusal of the framework repeats no value the caller sent. Against the built binary, for
//! every operation and collection of the catalog (`docs/cli/canon.cli.json`); machine values only.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// The value the calls send: no argument's type, set or form admits it.
const MARK: &str = "ZQ!mark 7";
/// The name the calls send for an option and a document key no operation declares.
const NAME: &str = "zqmarkname";
/// The refusals of the framework: before the handler, or of the contract's own operations.
const FRAMEWORK: [&str; 5] = [
    "INPUT_INVALID",
    "OPERATION_NOT_FOUND",
    "OPERATION_REQUIRED",
    "CURSOR_INVALID",
    "SKILL_NOT_FOUND",
];

fn catalog() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli/canon.cli.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("the checked-in catalog"))
        .expect("JSON")
}

/// `canon <args>` in `dir`, stdin closed, killed after 60 s.
fn run(dir: &Path, args: &[String]) -> Output {
    let mut child = hermetic::canon()
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn canon");
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().expect("wait").is_none() {
        assert!(
            Instant::now() < deadline,
            "canon {args:?} did not answer in 60 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().expect("output")
}

/// The answer without the pointers of `error.field` and `error.details[].field`, the one place a name the caller sent may stand.
fn without_fields(mut body: Value) -> Value {
    if let Some(error) = body.get_mut("error").and_then(Value::as_object_mut) {
        error.remove("field");
        for detail in error
            .get_mut("details")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            detail.as_object_mut().map(|detail| detail.remove("field"));
        }
    }
    body
}

/// The failure of a call: what it repeated, when it is a refusal of the framework that repeats `sent` outside a field pointer.
fn repeated(args: &[String], out: &Output, sent: &str) -> Option<String> {
    let body: Value = serde_json::from_slice(&out.stdout).ok()?;
    let code = body["error"]["code"].as_str()?;
    if !FRAMEWORK.contains(&code) {
        return None;
    }
    let rest = without_fields(body.clone()).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr);
    (rest.contains(sent) || stderr.contains(sent))
        .then(|| format!("canon {} -> {code}: {body}", args.join(" ")))
}

/// The catalog name of an argument entry (an object, or the name of a shared argument).
fn argument<'a>(entry: &'a Value, shared: &'a [Value]) -> Option<&'a Value> {
    match entry {
        Value::String(name) => shared
            .iter()
            .find(|argument| argument["name"] == name.as_str()),
        object => Some(object),
    }
}

/// atip.release052.07: a value no argument admits (of the wrong type, outside a set, against a form), a stray operand, a word that is
/// no command, a cursor and a guide id are repeated by no refusal of the framework, in its message, hint, `received` or anywhere else;
/// the name of an option or a document key no operation declares stands only in `error.field`.
#[test]
fn atip_release052_07_no_framework_refusal_repeats_what_the_caller_sent() {
    let catalog = catalog();
    let shared = canon_cli::spec::tree(&catalog).expect("tree")["arguments"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut calls: Vec<(Vec<String>, &str)> = Vec::new();
    for (id, operation) in canon_cli::spec::operations(&catalog) {
        let words: Vec<String> = id.split('.').map(str::to_string).collect();
        let call = |tail: &[&str]| {
            words
                .iter()
                .cloned()
                .chain(tail.iter().map(|word| (*word).to_string()))
                .chain(["--json".to_string()])
                .collect::<Vec<_>>()
        };
        calls.push((call(&[MARK]), MARK));
        calls.push((call(&[&format!("--{NAME}"), "1"]), NAME));
        calls.push((call(&["--input", &format!("{{\"{NAME}\": 1}}")]), NAME));
        for entry in operation["arguments"].as_array().into_iter().flatten() {
            let Some(argument) = argument(entry, &shared) else {
                continue;
            };
            let ruled = matches!(argument["valueType"].as_str(), Some("integer" | "enum"))
                || argument.get("domain").is_some()
                || argument.get("possibleValues").is_some();
            if ruled {
                let name = argument["name"].as_str().expect("a name");
                calls.push((
                    call(&["--input", &serde_json::json!({ name: MARK }).to_string()]),
                    MARK,
                ));
            }
            if argument["name"] == "cursor" {
                calls.push((call(&["--cursor", MARK]), MARK));
            }
        }
    }
    for collection in canon_cli::spec::collections(&catalog).keys() {
        let words: Vec<String> = collection
            .split('.')
            .map(str::to_string)
            .chain([NAME.to_string(), "--json".to_string()])
            .collect();
        calls.push((words, NAME));
    }
    calls.push((vec![NAME.to_string(), "--json".to_string()], NAME));
    calls.push((
        vec!["skills".into(), "get".into(), MARK.into(), "--json".into()],
        MARK,
    ));
    let dir = tempfile::tempdir().expect("a temp dir");
    let found: Vec<String> = std::thread::scope(|scope| {
        let chunks: Vec<_> = calls
            .chunks(calls.len().div_ceil(8))
            .map(|chunk| {
                scope.spawn(|| {
                    chunk
                        .iter()
                        .filter_map(|(args, sent)| repeated(args, &run(dir.path(), args), sent))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        chunks
            .into_iter()
            .flat_map(|chunk| chunk.join().expect("a chunk"))
            .collect()
    });
    assert!(
        found.is_empty(),
        "{} refusal(s) of the framework repeat what the caller sent:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// atip.release052.08: `SKILL_NOT_FOUND` carries no `received` and lists every guide id as `expected`; `CURSOR_INVALID`'s hint is
/// prose with no step. (`STORAGE_MIGRATION_REQUIRED` keeps its constant `received`, the old database's path: `remote_release051_26`.)
#[test]
fn atip_release052_08_the_guide_and_cursor_refusals_carry_no_value() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let json = |args: &[&str]| -> Value {
        let out = run(
            dir.path(),
            &args
                .iter()
                .map(|arg| (*arg).to_string())
                .collect::<Vec<_>>(),
        );
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
            panic!(
                "canon {args:?}: one JSON document ({e}): {}",
                String::from_utf8_lossy(&out.stdout)
            )
        })
    };
    let skill = json(&["skills", "get", "no-such-guide", "--json"]);
    assert_eq!(skill["error"]["code"], "SKILL_NOT_FOUND", "{skill}");
    assert!(skill["error"].get("received").is_none(), "{skill}");
    let guides = json(&["skills", "list", "--all", "--json"]);
    let ids: Vec<&str> = guides["data"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    let expected: Vec<&str> = skill["error"]["expected"]
        .as_array()
        .expect("expected")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(expected, ids, "{skill}");

    let cursor = json(&["skills", "list", "--cursor", "not-a-cursor", "--json"]);
    assert_eq!(cursor["error"]["code"], "CURSOR_INVALID", "{cursor}");
    assert!(
        cursor["error"]["hint"].get("operation").is_none()
            && cursor["error"]["hint"].get("arguments").is_none(),
        "{cursor}"
    );
    assert!(cursor["error"].get("received").is_none(), "{cursor}");
}
