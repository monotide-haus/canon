//! `atip.checkorder.16` (0.35 `canon-0-35-canon-check-order`, atip spec 11.7 step 6, 10.8.1): the argument object holds the default, a domain judges it, and a
//! constraint sees only what was given; an integer outside its bound is a domain's refusal, and text that is no integer is a failure to parse of the relaxed tree.
//! Against the built binary, on `canon query` (`--limit` has the default 100, the domain `minimum 1` and the rule `atMostOne(limit, all)`). The tests are named by
//! the scenario id so `canon evidence add-all` owns them.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;
use std::process::Output;

use serde_json::Value;
use tempfile::TempDir;

fn canon_in(dir: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn canon")
}

fn document(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

/// A repository `canon init` set up, so a call that passes the stateless checks can answer.
fn repo() -> TempDir {
    let dir = TempDir::new().expect("a repository");
    let out = canon_in(
        dir.path(),
        &["init", "--repo", ".", "--no-policy", "--no-harness"],
    );
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    dir
}

/// The refusal of `canon query --kind change <extra> --json`: exit 2, `INPUT_INVALID`, and its `reason`, `field` and `message`.
fn refusal(dir: &Path, extra: &[&str]) -> (String, String, String) {
    let mut args = vec!["query", "--kind", "change"];
    args.extend_from_slice(extra);
    args.push("--json");
    let out = canon_in(dir, &args);
    assert_eq!(
        out.status.code(),
        Some(2),
        "{extra:?}: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc = document(&out);
    assert_eq!(doc["ok"], false, "{extra:?}: {doc}");
    assert_eq!(doc["error"]["code"], "INPUT_INVALID", "{extra:?}: {doc}");
    let text = |key: &str| doc["error"][key].as_str().unwrap_or_default().to_string();
    (text("reason"), text("field"), text("message"))
}

/// atip.checkorder.16: the default of `--limit` is in the argument object, and a constraint over `limit` sees only what was given.
#[test]
fn atip_checkorder_16_a_default_is_read_and_a_constraint_sees_only_what_was_given() {
    let dir = repo();
    let operation = document(&canon_in(dir.path(), &["schema", "query", "--json"]));
    let limit = operation["data"]["arguments"]
        .as_array()
        .expect("arguments")
        .iter()
        .find(|argument| argument["name"] == "limit")
        .expect("--limit")
        .clone();
    assert_eq!(limit["default"], 100, "the command has a default: {limit}");
    let rule = operation["data"]["constraints"]
        .as_array()
        .expect("constraints")
        .iter()
        .find(|rule| {
            rule["rule"] == "atMostOne" && rule["names"] == serde_json::json!(["limit", "all"])
        });
    assert!(
        rule.is_some(),
        "`limit` is in a rule: {}",
        operation["data"]["constraints"]
    );

    // `--all` alone: the argument object holds `limit` 100 from its default, and the rule over (limit, all) does not see it.
    let out = canon_in(
        dir.path(),
        &["query", "--kind", "change", "--all", "--json"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(document(&out)["ok"], true);

    // The same rule sees `--limit` once it is given.
    for given in ["5", "99"] {
        let (reason, field, _) = refusal(dir.path(), &["--limit", given, "--all"]);
        assert_eq!(
            (reason.as_str(), field.as_str()),
            ("CONSTRAINT", "/all"),
            "--limit {given} --all"
        );
    }
}

/// atip.checkorder.16 (the failure path): a limit of 0 or -3 is parsed as an integer and refused by the domain stage; text that is no integer is refused
/// before the domain by the parse of the relaxed tree, which has no domain to name.
#[test]
fn atip_checkorder_16_an_integer_outside_its_bound_is_a_domain_and_no_integer_is_a_failure_to_parse()
 {
    let dir = repo();
    for outside in ["0", "-3"] {
        let (reason, field, message) = refusal(dir.path(), &[&format!("--limit={outside}")]);
        assert_eq!(
            (reason.as_str(), field.as_str()),
            ("INVALID_VALUE", "/limit"),
            "--limit={outside}"
        );
        assert!(
            message.contains("domain"),
            "--limit={outside} is the domain's: {message}"
        );
        // The domain answers before the rule that the call also breaks.
        let (reason, field, _) = refusal(dir.path(), &[&format!("--limit={outside}"), "--all"]);
        assert_eq!(
            (reason.as_str(), field.as_str()),
            ("INVALID_VALUE", "/limit"),
            "--limit={outside} --all"
        );
    }
    for text in ["abc", "1.5", "", "9007199254740993"] {
        let (reason, field, message) = refusal(dir.path(), &[&format!("--limit={text}")]);
        assert_eq!(
            (reason.as_str(), field.as_str()),
            ("INVALID_VALUE", "/limit"),
            "--limit={text}"
        );
        assert!(
            !message.contains("domain"),
            "`{text}` is no integer, a failure to parse and not a domain's refusal: {message}"
        );
        // A failure to parse answers before the rule that the call also breaks.
        let (reason, field, _) = refusal(dir.path(), &[&format!("--limit={text}"), "--all"]);
        assert_eq!(
            (reason.as_str(), field.as_str()),
            ("INVALID_VALUE", "/limit"),
            "--limit={text} --all"
        );
    }
    // A limit just inside the bound is not refused for it.
    let out = canon_in(
        dir.path(),
        &["query", "--kind", "change", "--limit", "1", "--json"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}
