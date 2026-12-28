//! canon remembers the plan it showed (0.63 `canon-0-63-remembered-plan`, scenarios `atip.memory.*`; ATIP-0041 1.6):
//! a session that previewed a plan commits it with `--commit` alone, and no session commits a plan it was not shown.
//!
//! Tests are named by scenario id (`atip_memory_03_…` proves `atip.memory.03`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

/// Two blobs no record binds, by the sha-256 of their content (`x`, `y`): what `artifacts prune` deletes.
const BLOB_X: &str = "2d711642b726b04401627ca9fbac32f5c8530fb1903cc4db02258717921a4881";
const BLOB_Y: &str = "a1fce4363854ff888cff4b8e7875d600c2682390412a8cf79b37d0b11148b0fa";

const OLD: &str = "delivery@1.0.0";
const NEW: &str = "delivery@2.0.0";

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// `canon <args> --json` in `session` (`CANON_SESSION`), with the variables `env`.
fn run_with(repo: &Path, session: Option<&str>, env: &[(&str, &str)], args: &[&str]) -> Output {
    let mut command = hermetic::canon();
    command.args(args).arg("--json").current_dir(repo);
    command.env_remove("CANON_SERVED");
    if let Some(session) = session {
        command.env("CANON_SESSION", session);
    }
    command.envs(env.iter().copied()).output().expect("canon")
}

fn run(repo: &Path, session: &str, args: &[&str]) -> Output {
    run_with(repo, Some(session), &[], args)
}

fn answer(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("not JSON ({e}): {out:?}"))
}

fn ok(repo: &Path, session: &str, args: &[&str]) -> Value {
    let out = run(repo, session, args);
    assert!(out.status.success(), "{args:?}: {out:?}");
    answer(&out)
}

/// The refusal of `args`: `(code, field, the answer)`.
fn refused(repo: &Path, session: &str, args: &[&str]) -> (String, String, Value) {
    let out = run(repo, session, args);
    assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
    let body = answer(&out);
    let member = |name: &str| body["error"][name].as_str().unwrap_or_default().to_string();
    (member("code"), member("field"), body)
}

fn blob(repo: &Path, hex: &str) -> std::path::PathBuf {
    repo.join(".canon/artifacts/sha256").join(hex)
}

fn put_blob(repo: &Path, hex: &str, content: &str) {
    std::fs::create_dir_all(repo.join(".canon/artifacts/sha256")).unwrap();
    std::fs::write(blob(repo, hex), content).unwrap();
}

/// A canon repository in git.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "x"]);
    ok(r, "setup", &["init", "--no-harness", "--no-agents-md"]);
    dir
}

/// A repository where `artifacts prune` has one blob to delete.
fn prunable() -> TempDir {
    let dir = repo();
    put_blob(dir.path(), BLOB_X, "x");
    dir
}

const PREVIEW: [&str; 2] = ["artifacts", "prune"];
const COMMIT: [&str; 3] = ["artifacts", "prune", "--commit"];

/// atip.memory.01 (F1): in a session, the printed next step names no digest, and the answer still carries it.
#[test]
fn atip_memory_01_a_preview_in_a_session_prints_a_commit_step_without_a_digest() {
    let dir = prunable();
    let shown = ok(dir.path(), "a", &PREVIEW);
    let step = &shown["meta"]["next"][0]["arguments"];
    assert_eq!(step["commit"], true, "{shown}");
    assert!(step.get("planDigest").is_none(), "{shown}");
    assert!(shown["data"]["planDigest"].is_string(), "{shown}");
    assert_eq!(shown["meta"]["contractVersion"], "2.1");
}

/// atip.memory.02 (F1, failure path): without a session, or on a canon server, the step keeps the digest.
#[test]
fn atip_memory_02_without_a_session_or_on_a_server_the_step_keeps_the_digest() {
    let dir = prunable();
    for (session, env) in [(None, &[][..]), (Some("a"), &[("CANON_SERVED", "1")][..])] {
        let out = run_with(dir.path(), session, env, &PREVIEW);
        let shown = answer(&out);
        assert_eq!(
            shown["meta"]["next"][0]["arguments"]["planDigest"], shown["data"]["planDigest"],
            "{session:?} {env:?}: {shown}"
        );
        let out = run_with(dir.path(), session, env, &COMMIT);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(blob(dir.path(), BLOB_X).is_file());
    }
}

/// atip.memory.03 (F2): a preview, then `--commit` alone, carries the plan out.
#[test]
fn atip_memory_03_commit_alone_carries_out_the_shown_plan() {
    let dir = prunable();
    ok(dir.path(), "a", &PREVIEW);
    let done = ok(dir.path(), "a", &COMMIT);
    assert_eq!(done["data"]["committed"], true, "{done}");
    assert!(!blob(dir.path(), BLOB_X).exists());
}

/// A repository where `findings settle` has one finding of a change that is gone.
fn unsettled() -> TempDir {
    let dir = repo();
    ok(
        dir.path(),
        "setup",
        &[
            "findings",
            "create",
            "--change",
            "gone",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "rev",
            "--summary",
            "x",
        ],
    );
    dir
}

/// A repository where `migrate` has the ignore lines to put back.
fn migratable() -> TempDir {
    let dir = repo();
    std::fs::write(dir.path().join(".gitignore"), "# mine\n").unwrap();
    dir
}

/// `--plan-digest ""` is not `--commit` alone: after `preview` it is refused and leaves the note, which `--commit` alone
/// then carries out.
fn an_empty_digest_recalls_nothing(dir: TempDir, preview: &[&str]) {
    let r = dir.path();
    let shown = ok(r, "a", preview);
    assert_ne!(shown["data"]["effects"], serde_json::json!([]), "{shown}");
    let empty = [preview, &["--commit", "--plan-digest", ""]].concat();
    let (code, field, _) = refused(r, "a", &empty);
    assert_eq!(
        (code.as_str(), field.as_str()),
        ("INPUT_INVALID", "/planDigest")
    );
    let done = ok(r, "a", &[preview, &["--commit"]].concat());
    assert_ne!(done["data"]["effects"], serde_json::json!([]), "{done}");
}

/// atip.memory.03 (F2, failure path), for `artifacts prune`.
#[test]
fn atip_memory_03_an_empty_digest_prunes_nothing() {
    an_empty_digest_recalls_nothing(prunable(), &PREVIEW);
}

/// atip.memory.03 (F2, failure path), for `findings settle`.
#[test]
fn atip_memory_03_an_empty_digest_settles_nothing() {
    let settle = ["findings", "settle", "--reason", "x", "--approver", "Ana"];
    an_empty_digest_recalls_nothing(unsettled(), &settle);
}

/// atip.memory.03 (F2, failure path), for `migrate`.
#[test]
fn atip_memory_03_an_empty_digest_migrates_nothing() {
    an_empty_digest_recalls_nothing(migratable(), &["migrate"]);
}

/// atip.memory.04 (F2, failure path): a preview commits once, even where the plan is the same again.
#[test]
fn atip_memory_04_a_second_commit_alone_is_refused_and_changes_nothing() {
    let dir = prunable();
    ok(dir.path(), "a", &PREVIEW);
    ok(dir.path(), "a", &COMMIT);
    put_blob(dir.path(), BLOB_X, "x");
    let (code, field, _) = refused(dir.path(), "a", &COMMIT);
    assert_eq!(
        (code.as_str(), field.as_str()),
        ("INPUT_INVALID", "/planDigest")
    );
    assert!(blob(dir.path(), BLOB_X).is_file());
}

/// atip.memory.05 (F3): after a stale plan is refused, a new preview commits.
#[test]
fn atip_memory_05_a_new_preview_after_a_stale_refusal_commits() {
    let dir = prunable();
    ok(dir.path(), "a", &PREVIEW);
    put_blob(dir.path(), BLOB_Y, "y");
    let (code, field, body) = refused(dir.path(), "a", &COMMIT);
    assert_eq!((code.as_str(), field.as_str()), ("PLAN_STALE", "/commit"));
    let step = &body["meta"]["next"][0];
    assert_eq!(step["operation"], "artifacts.prune", "{body}");
    assert!(step["arguments"].get("commit").is_none(), "{body}");
    ok(dir.path(), "a", &PREVIEW);
    ok(dir.path(), "a", &COMMIT);
    assert!(!blob(dir.path(), BLOB_Y).exists());
}

/// atip.memory.06 (F3, failure path): A previews, the content changes, B previews: A's commit is stale.
#[test]
fn atip_memory_06_another_sessions_preview_does_not_renew_mine() {
    let dir = prunable();
    ok(dir.path(), "a", &PREVIEW);
    put_blob(dir.path(), BLOB_Y, "y");
    ok(dir.path(), "b", &PREVIEW);
    let (code, _, _) = refused(dir.path(), "a", &COMMIT);
    assert_eq!(code, "PLAN_STALE");
    assert!(blob(dir.path(), BLOB_X).is_file() && blob(dir.path(), BLOB_Y).is_file());
}

/// A repository where the change `a` has a step of [`OLD`] done and may move to [`NEW`].
fn retirable() -> TempDir {
    let dir = repo();
    let r = dir.path();
    let config = r.join("canon.yaml");
    let current = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!("{}\nworkflows:\n  root: workflows\n", current.trim_end()),
    )
    .unwrap();
    std::fs::create_dir_all(r.join("workflows/delivery")).unwrap();
    for version in ["1.0.0", "2.0.0"] {
        std::fs::write(
            r.join(format!("workflows/delivery/{version}.yaml")),
            format!("schema: workflow/1\nid: delivery\nversion: {version}\ntitle: Delivery\nsteps:\n  - {{id: check, title: Check, requires: [], evidence: {{required: false, kind: command}}, next: []}}\n"),
        )
        .unwrap();
    }
    ok(r, "setup", &["workflows", "lock"]);
    ok(
        r,
        "setup",
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    ok(
        r,
        "setup",
        &[
            "changes",
            "create",
            "--id",
            "a",
            "--subject",
            "s",
            "--title",
            "A",
            "--actor",
            "planner",
        ],
    );
    ok(
        r,
        "setup",
        &[
            "workflows",
            "done",
            "a",
            "--workflow",
            OLD,
            "--step",
            "check",
            "--actor",
            "impl",
        ],
    );
    dir
}

const RETIRE: [&str; 7] = [
    "workflows",
    "retire",
    "a",
    "--workflow",
    OLD,
    "--successor",
    NEW,
];
const DECIDED: [&str; 4] = ["--rationale", "replaced", "--approver", "Ana"];

/// atip.memory.07 (F4): words added at the commit get the finished call, which runs and uses up the note.
#[test]
fn atip_memory_07_words_added_at_the_commit_get_the_finished_call() {
    let dir = retirable();
    let shown = ok(dir.path(), "a", &RETIRE);
    let digest = shown["data"]["planDigest"].as_str().unwrap().to_string();
    let added = [&RETIRE[..], &["--commit"], &DECIDED].concat();
    let (code, field, body) = refused(dir.path(), "a", &added);
    assert_eq!(
        (code.as_str(), field.as_str()),
        ("INPUT_INVALID", "/planDigest")
    );
    assert_eq!(
        body["meta"]["next"][0]["arguments"]["planDigest"],
        digest.as_str(),
        "{body}"
    );
    let finished = [added.as_slice(), &["--plan-digest", &digest]].concat();
    ok(dir.path(), "a", &finished);
    let (code, field, body) = refused(dir.path(), "a", &[&RETIRE[..], &["--commit"]].concat());
    assert_eq!(
        field, "/planDigest",
        "a note left over asks for the words alone: {body}"
    );
    assert_eq!(code, "INPUT_INVALID", "{body}");
    assert!(
        body["meta"]["next"][0]["arguments"]
            .get("planDigest")
            .is_none(),
        "the finished call used the note up: {body}"
    );
}

/// atip.memory.08 (F4, failure path): a session that previewed nothing gets no digest; the digest given still commits.
#[test]
fn atip_memory_08_a_session_shown_nothing_is_refused_while_anothers_note_stands() {
    let dir = prunable();
    let shown = ok(dir.path(), "a", &PREVIEW);
    let digest = shown["data"]["planDigest"].as_str().unwrap().to_string();
    let (code, field, body) = refused(dir.path(), "b", &COMMIT);
    assert_eq!(
        (code.as_str(), field.as_str()),
        ("INPUT_INVALID", "/planDigest")
    );
    assert!(!body.to_string().contains(&digest), "{body}");
    assert!(blob(dir.path(), BLOB_X).is_file());
    ok(
        dir.path(),
        "b",
        &["artifacts", "prune", "--commit", "--plan-digest", &digest],
    );
    assert!(!blob(dir.path(), BLOB_X).exists());
}
