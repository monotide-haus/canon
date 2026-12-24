//! `canon-0-63-1-pack-says-unread` (#409): a context pack reads the objects a checkout borrows, and names in `repo.unread` what
//! git could not read of the uncommitted changes. Against the built `canon` binary.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const REGIME: &str = "dev/canon/join-spine/9c93d024b1a2";
const MANIFEST: &str = r#"{"manifestVersion":1,"capabilityVersion":1,"selectedDocs":[],"examples":[],"toolSchemas":[],"injectedGuidance":[]}"#;
const LENT: &str = "GIT_ALTERNATE_OBJECT_DIRECTORIES";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn canon(dir: &Path, args: &[&str], lent: Option<&Path>) -> Output {
    let mut command = hermetic::canon();
    command.args(args).arg("--json").current_dir(dir);
    if let Some(lent) = lent {
        command.env(LENT, lent);
    }
    command.output().expect("spawn canon")
}

fn body(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not one JSON document ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

fn data(out: &Output) -> Value {
    assert_eq!(out.status.code(), Some(0), "{}", body(out));
    body(out)["data"].clone()
}

/// A canon project with no commit yet.
fn uncommitted() -> TempDir {
    let dir = TempDir::new().unwrap();
    let d = dir.path();
    git(d, &["init", "-q", "-b", "main"]);
    data(&canon(d, &["init", "--no-harness"], None));
    std::fs::write(d.join("m.json"), MANIFEST).unwrap();
    std::fs::write(d.join("a.txt"), "alpha\n").unwrap();
    std::fs::write(d.join("b.txt"), "beta\n").unwrap();
    dir
}

fn commit(dir: &Path) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "x"]);
}

fn committed() -> TempDir {
    let dir = uncommitted();
    commit(dir.path());
    dir
}

/// The pack `context-packs create` answers with.
fn pack(dir: &Path, lent: Option<&Path>) -> Value {
    data(&canon(
        dir,
        &["context-packs", "create", "--manifest", "m.json"],
        lent,
    ))
}

fn unread(pack: &Value) -> Vec<String> {
    pack["repo"]["unread"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|note| note.as_str().unwrap().to_string())
        .collect()
}

/// The loose object of the committed `file`.
fn object_of(dir: &Path, file: &str) -> PathBuf {
    let id = git(dir, &["rev-parse", &format!("HEAD:{file}")]);
    dir.join(".git/objects").join(&id[..2]).join(&id[2..])
}

/// Moves the old content of `file` out of the repository, to an object directory only the environment can name.
fn lend(dir: &Path, file: &str) -> TempDir {
    let object = object_of(dir, file);
    let lent = TempDir::new().unwrap();
    let kept = lent
        .path()
        .join(object.parent().unwrap().file_name().unwrap());
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::rename(&object, kept.join(object.file_name().unwrap())).unwrap();
    lent
}

/// dispatch.secret-scan.31 (F1): old content that is only lent gives the digest a full clone gives, for each of two edits.
#[test]
fn dispatch_secret_scan_31_lent_objects_give_the_digest_of_a_full_clone() {
    let dir = committed();
    let d = dir.path();
    let full: Vec<Value> = ["one\n", "two\n"]
        .iter()
        .map(|text| {
            std::fs::write(d.join("a.txt"), text).unwrap();
            pack(d, None)["repo"].clone()
        })
        .collect();
    assert_ne!(full[0]["stateDigest"], full[1]["stateDigest"]);
    let lent = lend(d, "a.txt");
    for (text, full) in ["one\n", "two\n"].iter().zip(&full) {
        std::fs::write(d.join("a.txt"), text).unwrap();
        assert_eq!(&pack(d, Some(lent.path()))["repo"], full);
    }
}

/// dispatch.secret-scan.32 (F1 failure path): without the variable the pack is made and names the file.
#[test]
fn dispatch_secret_scan_32_without_the_lent_directory_the_pack_names_the_file() {
    let dir = committed();
    let d = dir.path();
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    let _lent = lend(d, "a.txt");
    let notes = unread(&pack(d, None));
    assert!(
        notes.iter().any(|note| note.starts_with("a.txt: ")),
        "{notes:?}"
    );
}

/// dispatch.secret-scan.33 (F2): an old object is gone: the record names the file with git's message, keeps naming it when read
/// back, and an edit of another file still changes the digest.
#[test]
fn dispatch_secret_scan_33_a_missing_object_is_named_and_the_rest_is_still_hashed() {
    let dir = committed();
    let d = dir.path();
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    std::fs::write(d.join("b.txt"), "one\n").unwrap();
    std::fs::remove_file(object_of(d, "a.txt")).unwrap();
    let first = pack(d, None);
    let notes = unread(&first);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("a.txt: ") && notes[0].len() > "a.txt: ".len(),
        "{notes:?}"
    );
    assert!(
        !notes[0].contains(&d.display().to_string()),
        "no path of this machine: {notes:?}"
    );
    let id = first["id"].as_str().unwrap();
    let shown = data(&canon(d, &["context-packs", "get", id], None));
    assert_eq!(unread(&shown), notes);
    std::fs::write(d.join("b.txt"), "two\n").unwrap();
    assert_ne!(
        pack(d, None)["repo"]["stateDigest"],
        first["repo"]["stateDigest"]
    );
}

/// dispatch.secret-scan.34 (F2): a required filter that cannot run leaves a note, and the tree is not said to be clean.
#[test]
fn dispatch_secret_scan_34_a_failing_required_filter_is_not_a_clean_tree() {
    let dir = uncommitted();
    let d = dir.path();
    std::fs::write(d.join(".gitattributes"), "a.txt filter=broken\n").unwrap();
    commit(d);
    git(d, &["config", "filter.broken.clean", "false"]);
    git(d, &["config", "filter.broken.required", "true"]);
    // The same size as the committed content, so only the content says whether it changed.
    std::fs::write(d.join("a.txt"), "gamma\n").unwrap();
    let pack = pack(d, None);
    assert_eq!(pack["repo"]["dirty"], true, "{pack}");
    assert!(!unread(&pack).is_empty(), "{pack}");
}

/// dispatch.secret-scan.35 (F2): a run starts in the same state, and its pack carries the note.
#[test]
fn dispatch_secret_scan_35_a_run_starts_and_its_pack_carries_the_note() {
    let dir = committed();
    let d = dir.path();
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    std::fs::remove_file(object_of(d, "a.txt")).unwrap();
    data(&canon(
        d,
        &["runs", "create", "--role", "dev", "--regime", REGIME],
        None,
    ));
    let manifests: Vec<_> = std::fs::read_dir(d.join(".canon/context-packs/manifests"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(manifests.len(), 1, "{manifests:?}");
    let stored: Value = serde_json::from_slice(&std::fs::read(&manifests[0]).unwrap()).unwrap();
    assert!(
        unread(&stored)
            .iter()
            .any(|note| note.starts_with("a.txt: ")),
        "{stored}"
    );
}

/// dispatch.secret-scan.36 (F2 failure path): when git reads everything the record has no new field.
#[test]
fn dispatch_secret_scan_36_a_readable_tree_has_no_note() {
    let dir = committed();
    let d = dir.path();
    assert!(pack(d, None)["repo"].get("unread").is_none());
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    let changed = pack(d, None);
    assert_eq!(changed["repo"]["dirty"], true);
    assert!(changed["repo"].get("unread").is_none(), "{changed}");
}

/// dispatch.secret-scan.37 (F3): before the first commit there is nothing to compare with, and no note.
#[test]
fn dispatch_secret_scan_37_before_the_first_commit_there_is_no_note() {
    let dir = uncommitted();
    let made = pack(dir.path(), None);
    assert!(made["repo"].get("unread").is_none(), "{made}");
    assert!(made["repo"].get("commit").is_none(), "{made}");
}

/// dispatch.secret-scan.38 (F3 failure path): after the first commit the same folder with an unreadable change carries it.
#[test]
fn dispatch_secret_scan_38_after_the_first_commit_the_same_folder_carries_the_note() {
    let dir = uncommitted();
    let d = dir.path();
    assert!(unread(&pack(d, None)).is_empty());
    commit(d);
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    std::fs::remove_file(object_of(d, "a.txt")).unwrap();
    assert!(!unread(&pack(d, None)).is_empty());
}

/// dispatch.secret-scan.39 (F2): a release that does not know the field (0.62) drops it on reading, so the pack's id no longer
/// matches and it reports the pack as changed.
#[test]
fn dispatch_secret_scan_39_a_reader_that_does_not_know_the_note_reports_the_pack() {
    let dir = committed();
    let d = dir.path();
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    std::fs::remove_file(object_of(d, "a.txt")).unwrap();
    let id = pack(d, None)["id"].as_str().unwrap().to_string();
    let path = d.join(format!(".canon/context-packs/manifests/{id}.json"));
    let manifest = std::fs::read_to_string(&path).unwrap();
    // A key this reader does not know either: what 0.62 sees of `unread`.
    std::fs::write(&path, manifest.replace("\"unread\"", "\"notKnownHere\"")).unwrap();
    let out = canon(d, &["context-packs", "verify", &id], None);
    assert_eq!(out.status.code(), Some(1), "{}", body(&out));
    assert_eq!(body(&out)["error"]["code"], "CONTEXT_PACK_VERIFY_FAILED");
}
