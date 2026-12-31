//! 0.63 `canon-0-63-server`, the operations a canon server runs, through the real binary in a local folder: the one read of a
//! change, saving a text against the hash that was read, a change's links and files, and a person's approval of the text they
//! read.
//!
//! Each test is named by the scenario it proves (`.canon/specs/kind=feature/area=server/ops.feature`): `server_ops_01_…`
//! proves `server.ops.01`.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const CHANGE: &str = "add-login";
const BRIEF_ID: &str = ".canon~changes~add-login~brief.md";
const PULL_57: &str = "https://github.com/acme/widget/pull/57";

fn brief(outcome: &str) -> String {
    format!(
        "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\n{outcome} ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n"
    )
}

fn output(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// `canon <args>` in `repo`; `env` is what a server sets for one caller.
fn command(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Command {
    let mut command = hermetic::canon();
    command
        .args(args)
        .env_remove("CANON_TOKEN_NAME")
        .env_remove("CANON_CODE_COMMIT")
        .env_remove("CANON_RECORDS_REF")
        .env_remove("CANON_SERVED")
        .envs(env.iter().copied())
        .current_dir(repo);
    command
}

fn run_env(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> (Option<i32>, Value) {
    let out = command(repo, args, env)
        .arg("--json")
        .output()
        .expect("spawn canon");
    let body = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: not JSON ({e}): {}", output(&out)));
    (out.status.code(), body)
}

/// What a person reads after a write that succeeds.
fn printed(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let out = command(repo, args, env).output().expect("spawn canon");
    assert!(out.status.success(), "{args:?}: {}", output(&out));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The answer of a call that succeeds.
fn ok_env(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Value {
    let (exit, body) = run_env(repo, args, env);
    assert_eq!(exit, Some(0), "{args:?}: {body}");
    body
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    ok_env(repo, args, &[])
}

/// The `error` of a call that is refused with `code`.
fn refused(repo: &Path, args: &[&str], code: &str) -> Value {
    let (exit, body) = run_env(repo, args, &[]);
    assert_eq!(body["error"]["code"], code, "{args:?}: {body}");
    assert_ne!(exit, Some(0), "{args:?}: {body}");
    body["error"].clone()
}

fn string(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or_else(|| panic!("not a string: {value}"))
        .to_string()
}

fn brief_path(repo: &Path) -> PathBuf {
    repo.join(format!(".canon/changes/{CHANGE}/brief.md"))
}

/// A repository with one change whose brief passes its check, attributed to `a1` in session `s1`.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["config", "commit.gpgsign", "false"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let out = Command::new("git")
            .args(args)
            .current_dir(r)
            .output()
            .expect("spawn git");
        assert!(out.status.success(), "git {args:?}: {}", output(&out));
    }
    let out = hermetic::canon()
        .args(["init", "--no-harness", "--no-agents-md"])
        .current_dir(r)
        .output()
        .expect("spawn canon");
    assert!(out.status.success(), "{}", output(&out));
    ok(
        r,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            CHANGE,
            "--subject",
            "s",
            "--title",
            "Add login",
            "--actor",
            "a1",
            "--session",
            "s1",
        ],
    );
    std::fs::write(brief_path(r), brief("A visitor sees the saved cart.")).unwrap();
    ok(
        r,
        &[
            "briefs",
            "attribute",
            CHANGE,
            "--actor",
            "a1",
            "--session",
            "s1",
        ],
    );
    dir
}

fn view(repo: &Path) -> Value {
    ok(repo, &["changes", "get", CHANGE])["data"].clone()
}

fn save<'a>(id: &'a str, body: &'a str, expected: &'a str, actor: &'a str) -> [&'a str; 11] {
    [
        "texts",
        "put",
        id,
        "--content",
        body,
        "--expected",
        expected,
        "--actor",
        actor,
        "--session",
        actor,
    ]
}

fn approval_digest(repo: &Path) -> String {
    format!(
        "{CHANGE}={}",
        string(&view(repo)["brief"]["approvalDigest"])
    )
}

fn approve(digest: &str) -> [&str; 9] {
    [
        "briefs",
        "approve",
        CHANGE,
        "--approver",
        "alice",
        "--note",
        "approved as read",
        "--digest",
        digest,
    ]
}

#[test]
fn server_ops_01_a_second_save_from_the_same_text_is_refused_and_writes_nothing() {
    let dir = repo();
    let r = dir.path();
    let read = ok(r, &["texts", "get", BRIEF_ID])["data"].clone();
    let expected = string(&read["sha256"]);
    let first = brief("A visitor finds the saved cart.");
    let saved = ok(r, &save(BRIEF_ID, &first, &expected, "writer-a"))["data"].clone();

    let second = brief("A visitor keeps the saved cart.");
    let error = refused(
        r,
        &save(BRIEF_ID, &second, &expected, "writer-b"),
        "TEXT_CONFLICT",
    );
    assert_eq!(error["expected"], serde_json::json!([saved["sha256"]]));
    let current = &error["x-canon"]["current"];
    assert_eq!(current["sha256"], saved["sha256"], "{error}");
    assert_eq!(current["actor"], "writer-a", "{error}");
    assert!(current["at"].is_string(), "{error}");
    assert_eq!(std::fs::read_to_string(brief_path(r)).unwrap(), first);
}

#[test]
fn server_ops_02_a_text_that_does_not_pass_its_check_is_taken_back() {
    let dir = repo();
    let r = dir.path();
    let settings = r.join("canon.yaml");
    let configured = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(
        &settings,
        format!("{configured}\nworkflows:\n  root: workflows\n"),
    )
    .unwrap();

    let unread = format!(
        "---\nwaive: [\n---\n{}",
        brief("A visitor sees the saved cart.")
    );
    for (id, path, broken) in [
        ("canon.yaml", "canon.yaml", "storage: [\n"),
        (".canon~policy.yaml", ".canon/policy.yaml", "gate: [\n"),
        (
            "workflows~delivery~1.0.0.yaml",
            "workflows/delivery/1.0.0.yaml",
            "steps: [\n",
        ),
        (
            BRIEF_ID,
            ".canon/changes/add-login/brief.md",
            unread.as_str(),
        ),
        // A new text that does not pass leaves no file behind.
        (
            ".canon~specs~kind:feature~area:auth~broken.feature",
            ".canon/specs/kind=feature/area=auth/broken.feature",
            "not gherkin\n",
        ),
    ] {
        let file = r.join(path);
        let before = std::fs::read(&file).ok();
        let expected = match before {
            Some(_) => string(&ok(r, &["texts", "get", id])["data"]["sha256"]),
            None => "none".to_string(),
        };
        // Joined to its option: the front matter of a brief starts with `-`.
        let content = format!("--content={broken}");
        let args = [
            "texts",
            "put",
            id,
            &content,
            "--expected",
            &expected,
            "--actor",
            "writer-a",
            "--session",
            "writer-a",
        ];
        refused(r, &args, "TEXT_INVALID");
        assert_eq!(std::fs::read(&file).ok(), before, "{path}");
    }

    // A feature file outside the corpus would never be checked: no id names it.
    refused(
        r,
        &save(
            ".canon~specs~loose.feature",
            "not gherkin\n",
            "none",
            "writer-a",
        ),
        "TEXT_NOT_FOUND",
    );
    assert!(!r.join(".canon/specs/loose.feature").exists());

    // A brief with a blocker is a draft: it is saved, and the answer says what to check.
    let unfinished =
        brief("A visitor sees the saved cart.").replace("## Out of scope\n\nSocial sign-in.\n", "");
    let read = string(&ok(r, &["texts", "get", BRIEF_ID])["data"]["sha256"]);
    let saved = ok(r, &save(BRIEF_ID, &unfinished, &read, "writer-a"));
    assert_eq!(std::fs::read_to_string(brief_path(r)).unwrap(), unfinished);
    let warnings = saved["meta"]["warnings"].as_array();
    let warning = warnings
        .into_iter()
        .flatten()
        .find(|warning| warning["code"] == "BRIEF_SAVED_WITH_BLOCKERS")
        .unwrap_or_else(|| panic!("no warning: {saved}"));
    let said = string(&warning["message"]);
    assert!(
        said.contains("1 blocker(s)") && said.contains("brief.section-missing"),
        "{said}"
    );
    assert_eq!(
        saved["meta"]["next"][0]["operation"], "briefs.check",
        "{saved}"
    );
}

#[test]
fn server_ops_03_an_approval_of_an_old_digest_is_refused() {
    let dir = repo();
    let r = dir.path();
    let old = approval_digest(r);
    let read = ok(r, &["texts", "get", BRIEF_ID])["data"].clone();
    ok(
        r,
        &save(
            BRIEF_ID,
            &brief("A visitor finds the cart of every device."),
            &string(&read["sha256"]),
            "writer-a",
        ),
    );
    let error = refused(r, &approve(&old), "BRIEF_PAGE_STALE");
    assert_eq!(error["field"], "/digest", "{error}");
    assert_eq!(view(r)["approval"]["state"], "missing");
}

/// The one file of the ledger directory of `kind`.
fn record_of(repo: &Path, kind: &str) -> PathBuf {
    let dir = repo.join(format!(".canon/ledger/kind={kind}"));
    let files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

#[test]
fn server_ops_04_a_damaged_record_is_unreadable_and_a_deleted_one_missing() {
    let dir = repo();
    let r = dir.path();
    ok(r, &approve(&approval_digest(r)));
    let whole = view(r);
    assert_eq!(whole["complete"], true, "{whole}");
    assert_eq!(whole["approval"]["state"], "present", "{whole}");
    assert_eq!(whole["findings"]["state"], "missing", "{whole}");

    let record = record_of(r, "change_state");
    std::fs::write(&record, "{").unwrap();
    let damaged = view(r);
    assert_eq!(damaged["approval"]["state"], "unreadable", "{damaged}");
    assert_eq!(damaged["complete"], false, "{damaged}");
    let listed = ok(r, &["changes", "list"])["data"].clone();
    assert_eq!(listed["complete"], false, "{listed}");
    let rows = ok(r, &["briefs", "list"])["data"].clone();
    assert_eq!(rows["complete"], false, "{rows}");

    std::fs::remove_file(&record).unwrap();
    let deleted = view(r);
    assert_eq!(deleted["approval"]["state"], "missing", "{deleted}");
    assert_eq!(deleted["complete"], true, "{deleted}");

    refused(r, &["changes", "get", "no-such-change"], "CHANGE_NOT_FOUND");

    // A server names the commit: `--rev` may name that one, and no other.
    let commit = |rev: &str| {
        let out = Command::new("git")
            .args(["rev-parse", rev])
            .current_dir(r)
            .output()
            .expect("spawn git");
        assert!(out.status.success(), "{}", output(&out));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let named = commit("HEAD");
    let out = Command::new("git")
        .args(["commit", "-q", "--allow-empty", "-m", "y"])
        .current_dir(r)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "{}", output(&out));
    let env = [("CANON_CODE_COMMIT", named.as_str())];
    let at = ok_env(r, &["changes", "get", CHANGE, "--rev", &named], &env);
    assert_eq!(at["meta"]["x-canon"]["commit"], named.as_str(), "{at}");
    let tip = commit("HEAD");
    let (_, other) = run_env(r, &["changes", "get", CHANGE, "--rev", &tip], &env);
    assert_eq!(other["error"]["code"], "INPUT_INVALID", "{other}");
    assert_eq!(other["error"]["field"], "/rev", "{other}");
}

fn link<'a>(verb: &'a str, url: &'a str, actor: &'a str) -> [&'a str; 9] {
    [
        "changes",
        verb,
        CHANGE,
        "--url",
        url,
        "--actor",
        actor,
        "--session",
        actor,
    ]
}

#[test]
fn server_ops_05_a_link_added_twice_updates_and_a_pull_request_names_its_changes() {
    let dir = repo();
    let r = dir.path();
    ok(r, &link("link", PULL_57, "a1"));
    let again = ok(r, &link("link", PULL_57, "a1"));
    assert_eq!(again["data"]["unchanged"], true, "{again}");
    ok(r, &link("link", PULL_57, "a2"));
    let links = view(r)["links"].clone();
    assert_eq!(links["items"].as_array().unwrap().len(), 1, "{links}");
    assert_eq!(links["items"][0]["actor"], "a2", "{links}");

    let of_57 = ["changes", "list", "--pull-request", "57"];
    let changes = ok(r, &of_57)["data"]["changes"].clone();
    assert_eq!(changes.as_array().unwrap().len(), 1, "{changes}");
    assert_eq!(changes[0]["change"], CHANGE);
    ok(r, &link("unlink", PULL_57, "a2"));
    assert_eq!(ok(r, &of_57)["data"]["changes"], serde_json::json!([]));

    // Another repository has a pull request of the same number.
    let other = "https://github.com/acme/gadget/pull/57";
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "add-logout",
            "--subject",
            "s",
            "--title",
            "Add logout",
            "--actor",
            "a1",
            "--session",
            "s1",
        ],
    );
    ok(r, &link("link", PULL_57, "a1"));
    ok(
        r,
        &[
            "changes",
            "link",
            "add-logout",
            "--url",
            other,
            "--actor",
            "a1",
            "--session",
            "a1",
        ],
    );
    let error = refused(r, &of_57, "INPUT_INVALID");
    assert_eq!(error["field"], "/pullRequest", "{error}");
    let named = ok(r, &["changes", "list", "--pull-request", "acme/widget#57"])["data"].clone();
    assert_eq!(named["changes"].as_array().unwrap().len(), 1, "{named}");
    assert_eq!(named["changes"][0]["change"], CHANGE, "{named}");
    assert_eq!(
        named["notCounted"],
        serde_json::json!([{"change": "add-logout", "url": other}])
    );
}

#[test]
fn server_ops_06_what_was_written_since_the_approval_is_named_with_actor_and_token() {
    let dir = repo();
    let r = dir.path();
    ok(r, &approve(&approval_digest(r)));
    assert_eq!(view(r)["movedSinceApproval"], serde_json::json!([]));

    let settings = ok(r, &["texts", "get", "canon.yaml"])["data"].clone();
    let longer = format!("{}# a note\n", string(&settings["body"]));
    ok_env(
        r,
        &save("canon.yaml", &longer, &string(&settings["sha256"]), "a2"),
        &[("CANON_TOKEN_NAME", "host-b")],
    );
    ok(r, &link("link", PULL_57, "a3"));
    let moved = view(r)["movedSinceApproval"].clone();
    assert_eq!(moved.as_array().unwrap().len(), 2, "{moved}");
    assert_eq!(moved[0]["kind"], "settings", "{moved}");
    assert_eq!(moved[0]["target"], "canon.yaml", "{moved}");
    assert_eq!(moved[0]["actor"], "a2", "{moved}");
    assert_eq!(moved[0]["token"], "host-b", "{moved}");
    assert!(moved[0]["at"].is_string(), "{moved}");
    assert_eq!(moved[1]["kind"], "link", "{moved}");
    assert_eq!(moved[1]["actor"], "a3", "{moved}");
    assert!(moved[1]["at"].is_string(), "{moved}");
    assert!(moved[1].get("token").is_none(), "{moved}");
}

#[test]
fn server_ops_07_a_shown_brief_counts_only_for_the_token_and_session_it_was_shown_to() {
    let dir = repo();
    let r = dir.path();
    let caller = |token: &'static str, session: &'static str| {
        [("CANON_TOKEN_NAME", token), ("CANON_SESSION", session)]
    };
    ok_env(
        r,
        &["briefs", "get", CHANGE, "--body"],
        &caller("host-a", "sa"),
    );
    let relayed = [
        "briefs",
        "approve",
        CHANGE,
        "--approver",
        "alice",
        "--note",
        "yes",
        "--relayed-via",
        "ask",
        "--relay-ref",
        "issue:1",
        "--as",
        "implementer",
        "--actor",
        "impl",
    ];
    for other in [caller("host-b", "sa"), caller("host-a", "sb")] {
        let (_, body) = run_env(r, &relayed, &other);
        assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
        // No digest was given, so the refusal points at what made one necessary.
        assert_eq!(body["error"]["field"], "/relayedVia", "{body}");
    }
    ok_env(r, &relayed, &caller("host-a", "sa"));
}

/// `files put` of `source` as `id`, expecting a new file.
fn put<'a>(id: &'a str, source: &'a str) -> [&'a str; 9] {
    [
        "files",
        "put",
        id,
        "--parent",
        CHANGE,
        "--file",
        source,
        "--expected",
        "none",
    ]
}

/// A file outside the repository holding `bytes`.
fn outside(bytes: &[u8]) -> (TempDir, String) {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("receipt.json");
    std::fs::write(&file, bytes).unwrap();
    let path = file.to_str().unwrap().to_string();
    (dir, path)
}

#[test]
fn server_ops_08_a_change_holds_files_beside_its_brief() {
    let dir = repo();
    let r = dir.path();
    let (_outside, source) = outside(b"{\"ok\":true}");
    ok(r, &put("design~receipt.json", &source));
    let listed = ok(r, &["files", "list", "--parent", CHANGE])["data"]["files"].clone();
    assert_eq!(listed[0]["name"], "design/receipt.json", "{listed}");
    assert_eq!(view(r)["files"]["items"], listed);
    let got = ok(
        r,
        &["files", "get", "design~receipt.json", "--parent", CHANGE],
    )["data"]
        .clone();
    assert_eq!(got["content"], "eyJvayI6dHJ1ZX0=", "{got}");
}

/// Every file below `dir` with its bytes, by path.
fn files_below(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_below(&path));
        } else {
            let bytes = std::fs::read(&path).unwrap();
            found.push((path, bytes));
        }
    }
    found.sort();
    found
}

#[test]
fn server_ops_09_a_file_canon_writes_or_one_that_moved_is_not_written() {
    let dir = repo();
    let r = dir.path();
    let (_outside, source) = outside(b"{\"ok\":true}");
    ok(r, &put("design~receipt.json", &source));
    std::fs::write(&source, b"{\"ok\":false}").unwrap();
    // every file of the changes and the settings, with its bytes
    let held = || {
        let mut held = files_below(&r.join(".canon/changes"));
        held.push((
            r.join("canon.yaml"),
            std::fs::read(r.join("canon.yaml")).unwrap(),
        ));
        held
    };
    let before = held();
    refused(r, &put("design~receipt.json", &source), "FILE_CONFLICT");
    refused(r, &put("brief.md", &source), "FILE_INVALID");
    refused(r, &put("..~..~canon.yaml", &source), "FILE_INVALID");
    assert_eq!(held(), before);
    // where the path that leaves the change leads
    assert!(!r.join(".canon/canon.yaml").exists());
    refused(
        r,
        &["files", "list", "--parent", "no-such-change"],
        "CHANGE_NOT_FOUND",
    );
}

#[test]
fn server_ops_10_a_person_approves_the_text_read_by_its_digest() {
    let dir = repo();
    let r = dir.path();
    ok(r, &approve(&approval_digest(r)));
    let after = view(r);
    assert_eq!(after["status"], "approved", "{after}");
    assert_eq!(after["approval"]["approver"], "alice", "{after}");
    assert_eq!(after["approval"]["current"], true, "{after}");
    let rows = ok(r, &["briefs", "list"])["data"].clone();
    assert_eq!(rows["briefs"][0]["status"], "approved", "{rows}");
}

#[test]
fn server_ops_11_a_text_saved_against_the_hash_read_is_saved_once() {
    let dir = repo();
    let r = dir.path();
    let expected = string(&ok(r, &["texts", "get", BRIEF_ID])["data"]["sha256"]);
    let new = brief("A visitor finds the saved cart.");
    ok(r, &save(BRIEF_ID, &new, &expected, "writer-a"));
    // The same save again, as after a lost answer, adds nothing.
    let again = ok(r, &save(BRIEF_ID, &new, &expected, "writer-a"));
    assert_eq!(again["data"]["unchanged"], true, "{again}");
    assert_eq!(std::fs::read_to_string(brief_path(r)).unwrap(), new);

    // Every listed id reads the text the list names.
    let listed = ok(r, &["texts", "list", "--all"])["data"]["texts"].clone();
    for text in listed.as_array().unwrap() {
        let id = string(&text["id"]);
        assert_eq!(
            ok(r, &["texts", "get", &id])["data"]["sha256"],
            text["sha256"]
        );
    }
}

#[test]
fn server_ops_12_a_link_that_names_nothing_linkable_is_refused() {
    let dir = repo();
    let r = dir.path();
    refused(
        r,
        &link("link", "https://github.com/acme/widget/issues/3", "a1"),
        "INPUT_INVALID",
    );
    assert_eq!(view(r)["links"]["state"], "missing");
    let mut unlink = link("unlink", PULL_57, "a1");
    unlink[2] = "no-such-change";
    refused(r, &unlink, "CHANGE_NOT_FOUND");
}

#[test]
fn server_ops_13_a_text_that_does_not_exist_is_refused() {
    let dir = repo();
    let r = dir.path();
    refused(
        r,
        &["texts", "get", ".canon~changes~no-such-change~brief.md"],
        "TEXT_NOT_FOUND",
    );
    refused(r, &["texts", "list", "--cursor", "zz"], "CURSOR_INVALID");
}

/// The texts of `answer` that tell the caller what to do: next steps, the steps of a report and hints.
fn guidance(answer: &Value) -> Vec<String> {
    let steps = [
        &answer["meta"]["next"],
        &answer["data"]["next"],
        &answer["data"]["steps"],
    ];
    steps
        .iter()
        .filter_map(|list| list.as_array())
        .flatten()
        .flat_map(|step| ["command", "why", "reason", "arguments"].map(|key| &step[key]))
        .chain([&answer["error"]["hint"]])
        .filter(|said| !said.is_null())
        .map(Value::to_string)
        .collect()
}

/// A server's caller has no folder: along the loop of a change no next step, hint or result line names a file of one.
#[test]
fn a_server_names_the_calls_that_write_a_text_and_never_its_file() {
    let dir = repo();
    let r = dir.path();
    let env = [("CANON_TOKEN_NAME", "host-a"), ("CANON_SERVED", "1")];
    let mut said = Vec::new();
    let mut hear = |args: &[&str]| {
        let (_, answer) = run_env(r, args, &env);
        said.extend(guidance(&answer));
        answer
    };
    let author = ["--actor", "a1", "--session", "a1"];
    let id = ".canon~changes~add-search~brief.md";
    let mut lines = Vec::new();

    lines.push(printed(
        r,
        &[
            &[
                "changes",
                "create",
                "--id",
                "add-search",
                "--subject",
                "s",
                "--title",
                "Add search",
            ][..],
            &author,
        ]
        .concat(),
        &env,
    ));
    hear(&["status"]);
    hear(&["briefs", "get", "add-search"]);
    let refusal = hear(&["briefs", "check", "add-search"]);
    assert_eq!(refusal["error"]["code"], "BRIEF_CHECK_FAILED", "{refusal}");

    let read = hear(&["texts", "get", id]);
    let text = brief("A visitor finds a product by its name.");
    lines.push(printed(
        r,
        &save(id, &text, &string(&read["data"]["sha256"]), "a1"),
        &env,
    ));
    lines.push(printed(
        r,
        &[&["briefs", "attribute", "add-search"][..], &author].concat(),
        &env,
    ));
    hear(&["status"]);
    hear(&["briefs", "get", "add-search"]);
    let change = hear(&["changes", "get", "add-search"]);
    let digest = format!(
        "add-search={}",
        string(&change["data"]["brief"]["approvalDigest"])
    );
    // A person's click: a server names no token for it.
    lines.push(printed(
        r,
        &[
            "briefs",
            "approve",
            "add-search",
            "--approver",
            "alice",
            "--note",
            "approved as read",
            "--digest",
            &digest,
        ],
        &[("CANON_SERVED", "1")],
    ));
    hear(&["status"]);
    lines.push(printed(
        r,
        &[
            &[
                "scenarios",
                "create",
                "--id",
                "shop.search.01",
                "--subject",
                "s",
                "--title",
                "A product is found by its name",
                "--case",
                "happy",
                "--change",
                "add-search",
                "--flow",
                "F1",
            ][..],
            &author,
        ]
        .concat(),
        &env,
    ));
    hear(&["status"]);
    hear(&["gate", "check"]);

    let files: Vec<&str> = said
        .iter()
        .map(String::as_str)
        .chain(lines.iter().flat_map(|printed| printed.lines()))
        .filter(|text| text.contains(".canon/"))
        .collect();
    assert!(files.is_empty(), "{files:#?}");
    let way = format!("canon texts put {id} --content");
    assert!(
        said.iter().chain(&lines).any(|text| text.contains(&way)),
        "{said:#?} {lines:#?}"
    );
}

fn warned(answer: &Value, code: &str) -> bool {
    answer["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|warning| warning["code"] == code)
}

#[test]
fn a_server_gives_no_gitignore_warning_and_lists_no_command_it_refuses() {
    let dir = repo();
    let r = dir.path();
    let served = [("CANON_SERVED", "1")];
    std::fs::write(r.join(".gitignore"), "").unwrap();

    let search = ["search", "login"];
    assert!(warned(&ok(r, &search), "SEARCH_GITIGNORE_MISSING"));
    let there = ok_env(r, &search, &served);
    assert!(!warned(&there, "SEARCH_GITIGNORE_MISSING"), "{there}");

    let commands = |answer: Value| -> Vec<String> {
        answer["data"]["commands"]
            .as_array()
            .expect("commands")
            .iter()
            .map(|command| string(&command["command"]))
            .collect()
    };
    let here = commands(ok(r, &["context"]));
    let there = commands(ok_env(r, &["context"], &served));
    for refused in ["init", "migrate", "gate install-hooks", "runs create"] {
        assert!(here.iter().any(|command| command == refused), "{refused}");
        assert!(!there.iter().any(|command| command == refused), "{refused}");
    }
    assert!(
        there.iter().any(|command| command == "gate check"),
        "{there:?}"
    );
}

#[test]
fn a_server_s_refusals_of_a_task_and_a_plugin_ask_for_no_folder() {
    let dir = repo();
    let r = dir.path();
    let refusal = |args: &[&str], env: &[(&str, &str)], code: &str| {
        let (exit, body) = run_env(r, args, env);
        assert_eq!(
            (exit, body["error"]["code"].as_str()),
            (Some(2), Some(code)),
            "{body}"
        );
        (
            string(&body["error"]["message"]),
            body["error"]["hint"].to_string(),
        )
    };
    let served = [("CANON_SERVED", "1")];

    let task = ["tasks", "done", "1", "--parent", CHANGE];
    let (_, hint) = refusal(&task, &[], "TASK_NOT_FOUND");
    assert!(hint.contains("open the change's plan document"), "{hint}");
    let (message, hint) = refusal(&task, &served, "TASK_NOT_FOUND");
    let way = format!("canon files get tasks.md --parent {CHANGE}");
    assert!(hint.contains(&way), "{hint}");
    assert!(!message.contains(".canon/"), "{message}");

    let plugin = ["plugins", "sync", "some-plugin"];
    let (_, hint) = refusal(&plugin, &[], "PLUGIN_REQUIRED");
    assert!(hint.contains(".canon/plugins/"), "{hint}");
    let (_, hint) = refusal(&plugin, &served, "PLUGIN_REQUIRED");
    assert!(hint.contains("whoever runs the server"), "{hint}");
    assert!(!hint.contains(".canon/"), "{hint}");
}

/// The kinds `gate check` raised, and every word of its advisories and warnings.
fn advised(answer: &Value) -> (Vec<String>, String) {
    let advisories = answer["data"]["advisories"].as_array().expect("advisories");
    let kinds = advisories
        .iter()
        .map(|advisory| string(&advisory["kind"]))
        .collect();
    let said = format!(
        "{}{}",
        answer["data"]["advisories"], answer["meta"]["warnings"]
    );
    (kinds, said)
}

#[test]
fn a_server_s_advisories_and_warnings_name_no_file_of_a_folder() {
    let dir = repo();
    let r = dir.path();
    let served = [("CANON_SERVED", "1")];
    let policy = r.join(".canon/policy.yaml");
    std::fs::remove_file(&policy).unwrap();
    ok(r, &approve(&approval_digest(r)));
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "shop.cart.01",
            "--subject",
            "s",
            "--title",
            "The cart is kept",
            "--case",
            "happy",
            "--change",
            CHANGE,
            "--flow",
            "F1",
            "--actor",
            "a1",
        ],
    );
    for status in ["specced", "building"] {
        ok(r, &["subjects", "move", "s", "--to", status]);
    }
    // A policy nobody approved, with no `lint` section and code scopes that match nothing.
    std::fs::write(
        &policy,
        "code_scopes:\n  shop: [\"nowhere/**\"]\n  nothing: [\"src/**\"]\n",
    )
    .unwrap();
    // A step corrected after the approval: the approval holds and the check says so.
    let text = std::fs::read_to_string(brief_path(r)).unwrap();
    std::fs::write(brief_path(r), text.replace("issues the", "opens the")).unwrap();

    let check = ["gate", "check"];
    let (_, here) = advised(&ok(r, &check));
    assert!(here.contains(".canon/policy.yaml"), "{here}");

    let (kinds, there) = advised(&ok_env(r, &check, &served));
    for kind in [
        "spec_coverage_off",
        "policy_approval",
        "code_scopes",
        "approval_carried",
    ] {
        assert!(kinds.iter().any(|raised| raised == kind), "{kind}: {there}");
    }
    assert!(there.contains("BRIEF_APPROVAL_CARRIED"), "{there}");
    assert!(!there.contains(".canon/"), "{there}");
    let lines = printed(r, &check, &served);
    assert!(!lines.contains(".canon/"), "{lines}");

    ok_env(r, &["search", "login"], &served);
    std::fs::write(r.join(".canon/index/search.db"), "not a database").unwrap();
    let rebuilt = ok_env(r, &["search", "login"], &served);
    assert!(warned(&rebuilt, "SEARCH_INDEX_REBUILT"), "{rebuilt}");
    let warnings = rebuilt["meta"]["warnings"].to_string();
    assert!(!warnings.contains(".canon/"), "{warnings}");

    std::fs::remove_file(&policy).unwrap();
    let status = ok_env(r, &["status"], &served);
    assert!(warned(&status, "POLICY_MISSING"), "{status}");
    let warnings = status["meta"]["warnings"].to_string();
    assert!(!warnings.contains(".canon/"), "{warnings}");
}

/// What canon's formatter finds is written for a folder: a server says it without the folder's git, and names a text by
/// the id its caller saves it under.
#[test]
fn a_server_words_what_the_format_check_finds() {
    let dir = repo();
    let r = dir.path();
    let served = [("CANON_SERVED", "1")];
    let id = ".canon~specs~kind:feature~area:auth~login.feature";
    let unsigned =
        "Feature: auth login\n\n  @auth.login.01\n  Scenario: Sign in\n    Given a form\n";

    let put = save(id, unsigned, "none", "writer-a");
    let message = |env: &[(&str, &str)]| {
        let (_, answer) = run_env(r, &put, env);
        assert_eq!(answer["error"]["code"], "TEXT_INVALID", "{answer}");
        string(&answer["error"]["message"])
    };
    let here = message(&[]);
    assert!(here.contains("git history"), "{here}");
    let there = message(&served);
    assert!(there.contains(&format!("the text `{id}`")), "{there}");
    for folder in ["git", ".canon/", "kind=feature/"] {
        assert!(!there.contains(folder), "{folder}: {there}");
    }

    let file = r.join(".canon/specs/kind=feature/area=auth/login.feature");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, unsigned).unwrap();
    for args in [&["format"][..], &["inventory", "sync"]] {
        let (_, answer) = run_env(r, args, &served);
        let said = answer.to_string();
        assert!(said.contains("sibling scenario"), "{args:?}: {said}");
        assert!(!said.contains("git history"), "{args:?}: {said}");
    }
}

/// A server names a spec root on a layout canon no longer reads by its key in canon.yaml: its caller has no folder to look
/// for it in, and no `canon migrate`.
#[test]
fn a_server_names_the_spec_root_it_cannot_read_by_its_key() {
    let dir = repo();
    let r = dir.path();
    let old = r.join(".canon/specs/features/kind=feature/area=auth/login.feature");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "Feature: auth login\n").unwrap();

    let check = ["gate", "check"];
    let found = |env: &[(&str, &str)]| {
        let (_, answer) = run_env(r, &check, env);
        answer["data"]["violations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|violation| violation["subject"] == "root")
            .map(|violation| violation["message"].to_string())
            .collect::<String>()
    };
    let here = found(&[]);
    assert!(here.contains("canon migrate"), "{here}");
    let there = found(&[("CANON_SERVED", "1")]);
    assert!(there.contains("spec root `root` of canon.yaml"), "{there}");
    for folder in ["canon migrate", ".canon/specs"] {
        assert!(!there.contains(folder), "{folder}: {there}");
    }
}

#[test]
fn gate_risk_words_13_a_served_delegated_approval_waits_for_a_read_answer() {
    let dir = repo();
    let r = dir.path();
    let policy = r.join(".canon/policy.yaml");
    let current = std::fs::read_to_string(&policy).unwrap();
    std::fs::write(
        &policy,
        format!("{current}\ndelegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n    untouched: [deletion]\n"),
    )
    .unwrap();
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    let served = [("CANON_SERVED", "1")];
    let text = |front: &str| {
        format!(
            "---\n{front}\n---\n\n{}",
            brief("A visitor's saved cart is deleted on request.")
        )
    };
    let put = |front: &str| {
        std::fs::write(brief_path(r), text(front)).unwrap();
        ok(
            r,
            &[
                "briefs",
                "attribute",
                CHANGE,
                "--actor",
                "a1",
                "--session",
                "s1",
            ],
        );
    };
    let review = |round: &str| {
        let digest = approval_digest(r);
        ok_env(
            r,
            &[
                "reviews",
                "brief",
                CHANGE,
                "--as",
                "reviewer",
                "--actor",
                "rev-1",
                "--session",
                "s-rev-1",
                "--round",
                round,
                "--verdict",
                "approve",
                "--digest",
                &digest,
            ],
            &served,
        );
    };
    let approve = [
        "briefs",
        "approve",
        CHANGE,
        "--as",
        "orchestrator",
        "--actor",
        "orch-1",
        "--session",
        "orch-session",
        "--delegated",
    ];
    put("touches: [src/cart.rs]");
    review("1");
    let (exit, body) = run_env(r, &approve, &served);
    assert_ne!(exit, Some(0), "{body}");
    assert_eq!(body["error"]["reason"], "UNANSWERED_WORDS", "{body}");

    put(
        "touches: [src/cart.rs]\nwaive:\n  - rule: brief.no-kind\n    section: brief\n    reason: \"Only a layout change\"",
    );
    review("2");
    ok_env(r, &approve, &served);
}

/// On a server a workflow's receipt is a file of the code, one of the call, or one an earlier call kept beside the change.
#[test]
fn a_server_takes_a_receipt_kept_beside_the_change_and_no_other_file_of_its_folder() {
    let dir = repo();
    let r = dir.path();
    let settings = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    std::fs::write(
        r.join("canon.yaml"),
        format!("workflows:\n  root: workflows\n{settings}"),
    )
    .unwrap();
    std::fs::create_dir_all(r.join("workflows/review")).unwrap();
    std::fs::write(
        r.join("workflows/review/1.0.0.yaml"),
        "schema: workflow/1\nid: review\nversion: 1.0.0\ntitle: Review\nsteps:\n  - id: receipt\n    title: Receipt\n    requires: []\n    evidence: {required: true, kind: artifact}\n    next: []\n",
    )
    .unwrap();
    ok(r, &["workflows", "lock"]);
    let (_kept, source) = outside(b"{}\n");
    ok(r, &put("receipt.json", &source));

    let served = [("CANON_SERVED", "1")];
    let done = |evidence: &str| {
        let args = [
            "workflows",
            "done",
            CHANGE,
            "--workflow",
            "review@1.0.0",
            "--step",
            "receipt",
            "--evidence",
            evidence,
            "--actor",
            "a1",
            "--session",
            "s1",
        ];
        run_env(r, &args, &served)
    };
    for path in [
        "canon.yaml",
        ".canon/policy.yaml",
        ".git/config",
        "workflows/review/1.0.0.yaml",
    ] {
        let (exit, body) = done(path);
        assert_eq!(exit, Some(2), "{path}: {body}");
        assert_eq!(
            body["error"]["code"], "WORKFLOW_EVIDENCE_INVALID",
            "{path}: {body}"
        );
        assert_eq!(body["error"]["field"], "/evidence", "{path}: {body}");
    }
    let (exit, body) = done(&format!(".canon/changes/{CHANGE}/receipt.json"));
    assert_eq!(exit, Some(0), "{body}");
}

/// The files a call names for itself are the ones it brought: no other file of the server's folder is read for an evaluation, an
/// approval or a kept file.
#[test]
fn a_server_reads_only_the_files_a_call_brought_for_what_the_call_names() {
    let dir = repo();
    let r = dir.path();
    let served = [("CANON_SERVED", "1")];
    let id = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
    for args in [
        &put("copy.yaml", ".canon/policy.yaml")[..],
        &[
            "strategies",
            "promote",
            id,
            "--evaluation",
            "canon.yaml",
            "--approval",
            "canon.yaml",
        ],
    ] {
        let (exit, body) = run_env(r, args, &served);
        assert!(exit.is_some_and(|exit| exit != 0), "{args:?}: {body}");
        assert!(
            string(&body["error"]["message"]).contains("not a file of this call"),
            "{args:?}: {body}"
        );
    }
    std::fs::write(r.join("receipt.json"), "{}\n").unwrap();
    let brought = [
        ("CANON_SERVED", "1"),
        ("CANON_REQUEST_FILES", r#"{"receipt.json": "receipt.json"}"#),
    ];
    ok_env(r, &put("receipt.json", "receipt.json"), &brought);
}

/// server.front.30: a finding quotes a line of a record on the server, and none from outside the repository or from git's own
/// folder.
#[cfg(unix)]
#[test]
fn server_front_30_a_finding_quotes_no_file_that_lies_outside_the_repository() {
    let dir = repo();
    let r = dir.path();
    let (other, elsewhere) = outside(b"one line\n");
    std::os::unix::fs::symlink(other.path(), r.join("folder-link")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, r.join("file-link")).unwrap();
    std::os::unix::fs::symlink(".git", r.join("git-link")).unwrap();
    let mut seq = 0;
    let mut quote = |path: &str, env: &[(&str, &str)]| {
        seq += 1;
        let (number, file) = (seq.to_string(), format!("{path}:1-1"));
        #[rustfmt::skip]
        let args = [
            "findings", "create", "--change", CHANGE, "--round", "1", "--seq", &number, "--severity", "note",
            "--actor", "a1", "--summary", "a line", "--file-ref", &file,
        ];
        run_env(r, &args, env).1
    };
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(r)
        .output()
        .expect("spawn git");
    let head = String::from_utf8(head.stdout).unwrap();
    let served = [("CANON_SERVED", "1"), ("CANON_CODE_COMMIT", head.trim())];
    let mut read = Vec::new();
    for path in [
        ".git/config",
        "git-link/config",
        "folder-link/receipt.json",
        "file-link",
        &elsewhere,
    ] {
        let answer = quote(path, &served);
        if answer["error"]["reason"] != "FILE_REF_UNREADABLE" {
            read.push(format!("{path}: {answer}"));
        }
    }
    assert!(read.is_empty(), "{read:#?}");
    let findings = || {
        let mut held = files_below(&r.join(".canon"));
        held.retain(|(path, _)| path.to_str().unwrap().contains("kind=finding"));
        held
    };
    assert_eq!(findings(), [], "nothing is recorded");
    let brief = format!(".canon/changes/{CHANGE}/brief.md");
    let answer = quote(&brief, &served);
    assert_eq!(answer["ok"], true, "{answer}");
    let recorded: Value = serde_json::from_slice(&findings()[0].1).unwrap();
    let text = std::fs::read_to_string(r.join(&brief)).unwrap();
    let line = recorded["file_quote"]["exact"].as_str().unwrap();
    assert_eq!(line.trim_end(), text.lines().next().unwrap(), "{recorded}");
    let answer = quote("file-link", &[]);
    assert_eq!(answer["ok"], true, "a folder reads it as before: {answer}");
}

#[test]
fn gate_review_holds_14_a_server_names_the_edits_before_it_records_the_approval() {
    let dir = repo();
    let r = dir.path();
    let policy = r.join(".canon/policy.yaml");
    let current = std::fs::read_to_string(&policy).unwrap();
    std::fs::write(
        &policy,
        format!("{current}\ndelegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n    review_holds: later-edits\n"),
    )
    .unwrap();
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    let served = [("CANON_SERVED", "1")];
    let put = |outcome: &str| {
        std::fs::write(
            brief_path(r),
            format!("---\ntouches: []\n---\n\n{}", brief(outcome)),
        )
        .unwrap();
        ok(
            r,
            &[
                "briefs",
                "attribute",
                CHANGE,
                "--actor",
                "a1",
                "--session",
                "s1",
            ],
        );
    };
    put("A visitor sees the saved cart.");
    let reviewed = approval_digest(r);
    ok_env(
        r,
        &[
            "reviews",
            "brief",
            CHANGE,
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
            "--session",
            "s-rev-1",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &reviewed,
        ],
        &served,
    );
    put("A visitor finds the saved cart.");

    let mut approve = vec![
        "briefs",
        "approve",
        CHANGE,
        "--as",
        "orchestrator",
        "--actor",
        "orch-1",
        "--session",
        "orch-session",
        "--delegated",
    ];
    let (exit, body) = run_env(r, &approve, &served);
    assert_eq!(exit, Some(2), "{body}");
    assert_eq!(body["error"]["reason"], "EDITS_UNSHOWN", "{body}");
    let now = approval_digest(r);
    assert!(
        string(&body["error"]["message"]).contains(&format!("--digest {now}")),
        "{body}"
    );

    approve.extend(["--digest", &now]);
    let done = ok_env(r, &approve, &served);
    assert_eq!(
        done["data"]["delegation"]["editsSinceReview"]["sections"],
        serde_json::json!(["Desired outcome"]),
        "{done}"
    );
}

const DEFINITION_ID: &str = "workflows~delivery~1.0.0.yaml";
const RECEIPT: &str = ".canon/schemas/receipt.json";
const RECEIPT_ID: &str = ".canon~schemas~receipt.json";
const VERDICT: &str = ".canon/schemas/verdict.json";
const VERDICT_ID: &str = ".canon~schemas~verdict.json";
const SCHEMA: &str = "{\"type\": \"object\"}\n";
const OTHER_SCHEMA: &str = "{\"type\": \"string\"}\n";

/// A definition of `delivery@<version>` with one step, whose evidence is an artifact of `schema` when it names one, and
/// which is verified against `verdict` when that is named.
fn definition(version: &str, schema: Option<&str>, verdict: Option<&str>) -> String {
    let artifact = |schema: &str| format!("{{ required: true, kind: artifact, schema: {schema} }}");
    let evidence = schema.map_or_else(|| "{ required: true, kind: path }".to_string(), artifact);
    let verify = verdict.map_or_else(String::new, |schema| {
        format!(
            "    verify: {{ role: reviewer, evidence: {} }}\n",
            artifact(schema)
        )
    });
    format!(
        "schema: workflow/1\nid: delivery\nversion: {version}\ntitle: Delivery\nsteps:\n  - id: review\n    title: Review\n    evidence: {evidence}\n{verify}    next: []\n"
    )
}

/// [`repo`] with `workflows.root` set.
fn with_workflows() -> TempDir {
    let dir = repo();
    let settings = dir.path().join("canon.yaml");
    let configured = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(
        &settings,
        format!("{configured}\nworkflows:\n  root: workflows\n"),
    )
    .unwrap();
    dir
}

fn saved_text(repo: &Path, id: &str, body: &str, expected: &str) -> Value {
    ok(repo, &save(id, body, expected, "writer-a"))
}

fn sha(repo: &Path, id: &str) -> String {
    string(&ok(repo, &["texts", "get", id])["data"]["sha256"])
}

/// What the save warns of schemas that are not there yet; empty when it warns of none.
fn awaited(saved: &Value) -> String {
    saved["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|warning| warning["code"] == "WORKFLOW_SCHEMA_REQUIRED")
        .map_or_else(String::new, |warning| string(&warning["message"]))
}

fn listed(repo: &Path) -> Vec<(String, String)> {
    ok(repo, &["texts", "list", "--all"])["data"]["texts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|text| (string(&text["path"]), string(&text["kind"])))
        .collect()
}

#[test]
fn server_ops_14_a_definition_is_saved_before_the_schema_it_names() {
    let dir = with_workflows();
    let r = dir.path();
    let first = definition("1.0.0", Some(RECEIPT), Some(VERDICT));
    let said = awaited(&saved_text(r, DEFINITION_ID, &first, "none"));
    assert!(
        said.contains(RECEIPT_ID) && said.contains(VERDICT_ID),
        "{said}"
    );
    refused(r, &["workflows", "lock"], "WORKFLOW_CHECK_FAILED");
    refused(r, &["workflows", "check"], "WORKFLOW_CHECK_FAILED");
    let (exit, gate) = run_env(r, &["gate", "check"], &[]);
    assert_ne!(exit, Some(0), "{gate}");
    assert!(gate.to_string().contains(RECEIPT), "{gate}");
    let done = [
        "workflows",
        "done",
        CHANGE,
        "--workflow",
        "delivery@1.0.0",
        "--step",
        "review",
        "--evidence",
        "canon.yaml",
    ];
    let writer = [("CANON_ACTOR", "a1"), ("CANON_SESSION", "s1")];
    let (exit, body) = run_env(r, &done, &writer);
    assert_eq!(exit, Some(2), "{body}");
    assert!(!r.join(".canon/ledger/kind=workflow_event").exists());

    saved_text(r, RECEIPT_ID, SCHEMA, "none");
    refused(r, &["workflows", "lock"], "WORKFLOW_CHECK_FAILED");
    // the same definition again still waits for the other one
    let said = awaited(&saved_text(r, DEFINITION_ID, &first, "none"));
    assert!(
        said.contains(VERDICT_ID) && !said.contains(RECEIPT_ID),
        "{said}"
    );
    saved_text(r, VERDICT_ID, SCHEMA, "none");
    let schemas: Vec<String> = listed(r)
        .into_iter()
        .filter(|(_, kind)| kind == "schema")
        .map(|(path, _)| path)
        .collect();
    assert_eq!(schemas, [RECEIPT, VERDICT]);
    assert_eq!(ok(r, &["texts", "get", RECEIPT_ID])["data"]["body"], SCHEMA);
    ok(r, &["workflows", "lock"]);

    // saving the definition again without the name ends the wait too
    let id = "workflows~delivery~1.1.0.yaml";
    let waits = definition("1.1.0", Some(".canon/schemas/later.json"), None);
    assert!(!awaited(&saved_text(r, id, &waits, "none")).is_empty());
    refused(r, &["workflows", "lock"], "WORKFLOW_CHECK_FAILED");
    let plain = definition("1.1.0", None, None);
    assert_eq!(awaited(&saved_text(r, id, &plain, &sha(r, id))), "");
    ok(r, &["workflows", "lock"]);
}

#[test]
fn server_ops_15_a_path_no_definition_names_is_no_text_and_nothing_of_canons_becomes_one() {
    let dir = with_workflows();
    let r = dir.path();
    let receipt = r.join(RECEIPT);
    let early = save(RECEIPT_ID, SCHEMA, "none", "writer-a");
    refused(r, &early, "TEXT_NOT_FOUND");
    assert!(!receipt.exists());

    saved_text(
        r,
        DEFINITION_ID,
        &definition("1.0.0", Some(RECEIPT), None),
        "none",
    );
    for broken in ["not json", "{\"type\": 12}"] {
        refused(
            r,
            &save(RECEIPT_ID, broken, "none", "writer-a"),
            "TEXT_INVALID",
        );
        assert!(!receipt.exists(), "{broken}");
    }
    // a name canon does not wait for takes the definition back: nothing could bring the file
    let second = "workflows~delivery~2.0.0.yaml";
    let approval = definition("2.0.0", Some(".canon/policy.approval.json"), None);
    refused(
        r,
        &save(second, &approval, "none", "writer-a"),
        "TEXT_INVALID",
    );

    // a definition that stands in the repository, however it came there, makes no file of canon's a text
    std::fs::write(
        r.join("canon.project.yaml"),
        "defaultProfile: default\nvocabDir: .canon/words\n",
    )
    .unwrap();
    for path in [
        ".canon/changes/add-login/authors.jsonl",
        ".canon/policy.approval.json",
        ".canon/ledger/kind=evidence/x.json",
        ".canon/archive/kind=evidence/x.json",
        ".canon/index/x.json",
        ".canon/specs/x.json",
        ".canon/artifacts/x.json",
        ".canon/vocab/x.json",
        ".canon/words/x.json",
        // a folder in the place of a file of canon's, a folder only canon reads, and one that is the ledger where case folds
        ".canon/policy.approval.json/x.json",
        ".canon/prompts/reviewer/v1.json",
        ".canon/Ledger/x.json",
    ] {
        let named = r.join("workflows/delivery/2.0.0.yaml");
        std::fs::write(&named, definition("2.0.0", Some(path), None)).unwrap();
        let file = r.join(path);
        let before = std::fs::read(&file).ok();
        let id = path.replace('/', "~").replace('=', ":");
        refused(r, &save(&id, SCHEMA, "none", "writer-a"), "TEXT_NOT_FOUND");
        assert_eq!(std::fs::read(&file).ok(), before, "{path}");
        assert!(listed(r).iter().all(|(listed, _)| listed != path), "{path}");
        std::fs::remove_file(named).unwrap();
    }

    saved_text(r, RECEIPT_ID, SCHEMA, "none");
    ok(r, &["workflows", "lock"]);
}

#[test]
fn server_ops_16_the_schema_of_a_locked_version_keeps_its_bytes() {
    let dir = with_workflows();
    let r = dir.path();
    saved_text(
        r,
        DEFINITION_ID,
        &definition("1.0.0", Some(RECEIPT), None),
        "none",
    );
    saved_text(r, RECEIPT_ID, SCHEMA, "none");
    ok(r, &["workflows", "lock"]);
    let file = r.join(RECEIPT);
    let read = sha(r, RECEIPT_ID);

    let other = save(RECEIPT_ID, OTHER_SCHEMA, &read, "writer-a");
    refused(r, &other, "TEXT_INVALID");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), SCHEMA);
    assert_eq!(sha(r, RECEIPT_ID), read);
    saved_text(r, RECEIPT_ID, SCHEMA, &read);

    // a file that is gone comes back with the locked bytes alone
    std::fs::remove_file(&file).unwrap();
    let other = save(RECEIPT_ID, OTHER_SCHEMA, "none", "writer-a");
    refused(r, &other, "TEXT_INVALID");
    assert!(!file.exists());
    saved_text(r, RECEIPT_ID, SCHEMA, "none");
    ok(r, &["workflows", "check"]);
}

#[test]
fn server_ops_18_a_schema_outside_canon_is_a_file_of_the_code() {
    let dir = with_workflows();
    let r = dir.path();
    // one of the code, and one under `workflows.root`, which was saved as a workflow text before
    let paths = ["schemas/receipt.json", "workflows/shared/verdict.json"];
    for path in paths {
        let file = r.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, SCHEMA).unwrap();
    }
    saved_text(
        r,
        DEFINITION_ID,
        &definition("1.0.0", Some(paths[0]), Some(paths[1])),
        "none",
    );
    for path in paths {
        let id = path.replace('/', "~");
        let other = save(&id, OTHER_SCHEMA, "none", "writer-a");
        let error = refused(r, &other, "TEXT_NOT_FOUND");
        assert!(error["hint"].to_string().contains("commit"), "{error}");
        assert_eq!(std::fs::read_to_string(r.join(path)).unwrap(), SCHEMA);
    }
    assert!(
        listed(r)
            .iter()
            .all(|(path, _)| !paths.contains(&path.as_str()))
    );
    ok(r, &["workflows", "lock"]);
}
