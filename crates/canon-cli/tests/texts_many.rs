//! `texts get` of several ids through the real binary (`canon-0-68-move-gaps` F2): one entry for each id in the order
//! asked, an unreadable one as that entry's error, and pages bounded by the bytes of the texts.
//!
//! Each test is named by the scenario it proves (`.canon/specs/kind=feature/area=server/front.feature`).

use std::path::Path;
use std::process::Output;

#[path = "support/hermetic.rs"]
mod hermetic;

use serde_json::{json, Value};
use tempfile::TempDir;

const AREA: &str = ".canon/specs/kind=feature/area=app";

/// A repository whose feature files are `files`, each a name and its bytes.
fn repo(files: &[(&str, &[u8])]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "specs:\n  roots:\n    - id: app\n      root: .canon/specs\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.path().join(AREA)).unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.path().join(AREA).join(name), bytes).unwrap();
    }
    dir
}

fn id(name: &str) -> String {
    format!(".canon~specs~kind:feature~area:app~{name}")
}

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn answer(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        panic!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// `texts get <args> --json`, which succeeds.
fn get(repo: &Path, args: &[&str]) -> Value {
    let out = canon(repo, &[&["texts", "get"][..], args, &["--json"]].concat());
    let answered = answer(&out);
    assert!(out.status.success(), "{args:?}: {answered:#}");
    answered
}

fn ids_of(answered: &Value) -> Vec<&str> {
    let texts = answered["data"]["texts"].as_array().expect("texts");
    texts
        .iter()
        .map(|text| text["id"].as_str().unwrap())
        .collect()
}

#[test]
fn server_front_31_an_input_batch_of_420_ids_is_one_answer_in_the_order_asked() {
    let body = format!("Feature: f\n{}", "  # a line of a feature\n".repeat(230));
    let names: Vec<String> = (0..420).map(|n| format!("f{n:03}.feature")).collect();
    let files: Vec<(&str, &[u8])> = names
        .iter()
        .map(|name| (name.as_str(), body.as_bytes()))
        .collect();
    let dir = repo(&files);
    assert!(body.len() * names.len() > 2_200_000);
    // asked in the reverse of the order the files sort in
    let asked: Vec<Value> = names.iter().rev().map(|n| json!({"id": id(n)})).collect();
    std::fs::write(dir.path().join("ids.json"), json!(asked).to_string()).unwrap();

    let answered = get(dir.path(), &["--input", "ids.json"]);
    let expected: Vec<String> = names.iter().rev().map(|n| id(n)).collect();
    assert_eq!(ids_of(&answered), expected);
    for text in answered["data"]["texts"].as_array().unwrap() {
        assert_eq!(text["body"], body.as_str());
    }
    assert_eq!(answered["meta"]["page"]["returned"], 420);
    assert_eq!(answered["meta"]["page"].get("nextCursor"), None);
}

#[test]
fn server_front_31_one_id_is_answered_as_before_and_a_batch_of_one_as_a_batch() {
    let dir = repo(&[("a.feature", b"Feature: a\n")]);
    let a = id("a.feature");
    let one = get(dir.path(), &[&a]);
    assert_eq!(one["data"]["body"], "Feature: a\n");
    assert_eq!(one["data"].get("texts"), None);
    let missing = canon(dir.path(), &["texts", "get", &id("b.feature"), "--json"]);
    assert_eq!(missing.status.code(), Some(2));
    assert_eq!(answer(&missing)["error"]["code"], "TEXT_NOT_FOUND");

    for input in [
        json!([{"id": a}]).to_string(),
        json!({"id": a, "each": true}).to_string(),
    ] {
        let many = get(dir.path(), &["--input", &input]);
        assert_eq!(
            many["data"]["texts"][0]["sha256"], one["data"]["sha256"],
            "{input}"
        );
    }
    let two = get(dir.path(), &[&a, "canon.yaml"]);
    assert_eq!(ids_of(&two), [a.as_str(), "canon.yaml"]);
    // the elements of a batch are ids of one call: they cannot each name a repository
    let apart = json!([{"id": a, "repo": "."}, {"id": a, "repo": "other"}]).to_string();
    let refused = canon(dir.path(), &["texts", "get", "--input", &apart, "--json"]);
    assert_eq!(answer(&refused)["error"]["code"], "INPUT_INVALID");
}

#[test]
fn server_front_32_an_id_that_cannot_be_read_is_that_entrys_error() {
    let dir = repo(&[("a.feature", b"Feature: a\n"), ("b.feature", b"\xff\xfe")]);
    let (a, b, none) = (id("a.feature"), id("b.feature"), id("none.feature"));
    let answered = get(dir.path(), &[&none, &a, &b]);
    assert_eq!(ids_of(&answered), [none.as_str(), a.as_str(), b.as_str()]);
    let texts = &answered["data"]["texts"];
    assert_eq!(texts[0]["error"]["code"], "TEXT_NOT_FOUND", "{answered:#}");
    assert_eq!(texts[0]["error"]["field"], "/id", "{answered:#}");
    assert_eq!(texts[1]["body"], "Feature: a\n");
    assert_eq!(texts[1].get("error"), None);
    assert_eq!(texts[2]["error"]["code"], "TEXT_INVALID", "{answered:#}");
    assert_eq!(texts[2].get("body"), None);
    assert_eq!(texts[2]["error"]["field"], "/also/1", "{answered:#}");
    // in a batch the id is that of its element, and an element names one
    let asked = json!([{"id": a}, {"id": none}]).to_string();
    let batch = get(dir.path(), &["--input", &asked]);
    assert_eq!(
        batch["data"]["texts"][1]["error"]["field"], "/1/id",
        "{batch:#}"
    );
    let two = json!([{"id": a, "also": [b]}]).to_string();
    let refused = canon(dir.path(), &["texts", "get", "--input", &two, "--json"]);
    assert_eq!(answer(&refused)["error"]["code"], "INPUT_INVALID");
}

#[test]
fn server_front_32_pages_hold_8_mib_and_a_larger_text_is_a_page_of_its_own() {
    const MIB: usize = 1024 * 1024;
    let third = vec![b'#'; 3 * MIB];
    let larger = vec![b'#'; 9 * MIB];
    let dir = repo(&[
        ("a.feature", &third),
        ("b.feature", &third),
        ("c.feature", &third),
        ("d.feature", &larger),
        ("e.feature", b"Feature: e\n"),
    ]);
    let ids: Vec<String> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|name| id(&format!("{name}.feature")))
        .collect();
    let asked: Vec<&str> = ids.iter().map(String::as_str).collect();
    let pages = |more: &[&str]| -> Vec<Vec<String>> {
        let mut pages = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut args = [asked.as_slice(), more].concat();
            args.extend(cursor.as_deref());
            let answered = get(dir.path(), &args);
            pages.push(ids_of(&answered).iter().map(ToString::to_string).collect());
            assert_eq!(answered["meta"]["page"]["total"], 5);
            let Some(next) = answered["meta"]["page"]["nextCursor"].as_str() else {
                return pages;
            };
            assert_eq!(answered["meta"]["next"][0]["arguments"]["cursor"], next);
            cursor = Some(format!("--cursor={next}"));
            assert!(pages.len() < 6, "the cursor does not move");
        }
    };
    let of = |places: &[usize]| places.iter().map(|at| ids[*at].clone()).collect::<Vec<_>>();
    assert_eq!(pages(&[]), [of(&[0, 1]), of(&[2]), of(&[3]), of(&[4])]);
    assert_eq!(
        pages(&["--limit=1"]),
        [of(&[0]), of(&[1]), of(&[2]), of(&[3]), of(&[4])]
    );

    // a cursor is for the ids it was given with
    let first = get(dir.path(), &asked);
    let cursor = format!(
        "--cursor={}",
        first["meta"]["page"]["nextCursor"].as_str().unwrap()
    );
    let other = canon(
        dir.path(),
        &["texts", "get", &ids[4], &ids[0], &cursor, "--json"],
    );
    assert_eq!(answer(&other)["error"]["code"], "CURSOR_INVALID");
}
