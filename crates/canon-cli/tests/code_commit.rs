//! 0.63 `canon-0-63-server` through the real binary: the folder a canon server keeps for a repository. It holds the
//! records and the settings, git has the product's commits, and none of the product's files are on disk. The commit that
//! is judged comes with each call (`CANON_CODE_COMMIT`), and `gate check --pull-request` judges the changes linked to it.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Output, Stdio};

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;
mod support;

use canon_model::{
    Actor, Change, ChangeId, ChangeStatus, Envelope, RecordKind, RoleId, Subject, SubjectId,
    SubjectStatus,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{Duration, Utc};
use serde_json::Value;
use tempfile::TempDir;

const RECORDS_REF: &str = "refs/canon/records";
const POLICY: &str = "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    evidence-stale: { level: error, options: { max_commits_behind: 1 } }\n";
const REPORT: &str =
    r#"<testsuite><testcase classname="core" name="core.engine.01 runs"/></testsuite>"#;
const PULL_57: &str = "https://github.com/acme/app/pull/57";
const NOT_THERE: &str = "abababababababababababababababababababab";

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
        .current_dir(repo)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", text(&out.stderr));
    text(&out.stdout).trim().to_string()
}

fn write(repo: &Path, rel: &str, body: &str) {
    let path = repo.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

/// `canon <args>` in `repo`; with `commit`, as a server starts it for a call about that commit.
fn command(repo: &Path, commit: Option<&str>, args: &[&str]) -> Command {
    let mut command = hermetic::canon();
    command
        .args(args)
        .env("CANON_ACTOR", "canon")
        .env("CANON_SESSION", "sess-server")
        .env_remove("CANON_CODE_COMMIT")
        .env_remove("CANON_RECORDS_REF")
        .current_dir(repo);
    if let Some(commit) = commit {
        command
            .env("CANON_CODE_COMMIT", commit)
            .env("CANON_RECORDS_REF", RECORDS_REF);
    }
    command
}

fn ok(repo: &Path, commit: Option<&str>, args: &[&str]) -> String {
    let out = command(repo, commit, args).output().expect("spawn canon");
    assert!(
        out.status.success(),
        "canon {args:?}: {}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    text(&out.stdout)
}

/// What a gate check answered: its exit status and its report.
#[derive(Debug)]
struct Judged {
    exit: Option<i32>,
    data: Value,
}

impl Judged {
    fn of(out: &Output) -> Self {
        let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
            panic!("not JSON ({e}): {}{}", text(&out.stdout), text(&out.stderr))
        });
        Self {
            exit: out.status.code(),
            data: body["data"].clone(),
        }
    }

    fn verdict(&self) -> (Option<i32>, &str) {
        (self.exit, self.data["verdict"].as_str().unwrap_or("absent"))
    }

    /// `<class> <subject>` of each violation.
    fn violations(&self) -> Vec<String> {
        self.data["violations"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| {
                format!(
                    "{} {}",
                    v["class"].as_str().unwrap_or_default(),
                    v["subject"].as_str().unwrap_or_default()
                )
            })
            .collect()
    }
}

fn gate(repo: &Path, commit: Option<&str>, extra: &[&str]) -> Judged {
    let mut args = vec!["gate", "check", "--json"];
    args.extend_from_slice(extra);
    Judged::of(&command(repo, commit, &args).output().expect("spawn canon"))
}

/// The product's repository, as a person has it checked out, and the server's folder made from it.
struct World {
    _dirs: (TempDir, TempDir),
    local: std::path::PathBuf,
    server: std::path::PathBuf,
    /// The commit the evidence of `core.engine.01` was recorded on.
    first: String,
    /// Two commits later: `core/lib.rs` is another, so that evidence is stale.
    last: String,
    /// The code of `first` as one commit that does not descend from it, as a squash merge leaves it.
    squashed: String,
}

/// Change `add-engine` (subject `engine`, scenario `core.engine.01`, evidenced) and change `half-done` (subject
/// `screen`, scenario `app.screen.01`, no evidence).
fn world() -> World {
    let dirs = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let (local, server) = (dirs.0.path().to_path_buf(), dirs.1.path().to_path_buf());

    git(&local, &["init", "-q", "-b", "main"]);
    ok(&local, None, &["init", "--repo", ".", "--no-policy"]);
    let config = std::fs::read_to_string(local.join("canon.yaml")).unwrap();
    write(
        &local,
        "canon.yaml",
        &format!("{config}\ncode:\n  exclude: [\"docs/**\"]\n"),
    );
    write(&local, "core/lib.rs", "pub fn before() {}\n");
    git(&local, &["add", "-A", "--", ".", ":!.canon"]);
    git(&local, &["commit", "-q", "-m", "start"]);
    let start = git(&local, &["rev-parse", "HEAD"]);
    write(&local, "core/lib.rs", "pub fn engine() {}\n");
    git(&local, &["commit", "-qam", "engine"]);
    let first = git(&local, &["rev-parse", "HEAD"]);
    let squashed = git(
        &local,
        &[
            "commit-tree",
            "-p",
            &start,
            "-m",
            "engine (#57)",
            "HEAD^{tree}",
        ],
    );

    policy::put(&local, POLICY);
    for (id, subject) in [("core.engine.01", "engine"), ("app.screen.01", "screen")] {
        let mut parts = id.split('.');
        let (area, surface) = (parts.next().unwrap(), parts.next().unwrap());
        let stamp = "# canon: {\"schema\":1,\"at\":\"2026-10-12T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}";
        write(
            &local,
            &format!(".canon/specs/kind=feature/area={area}/{surface}.feature"),
            &format!(
                "Feature: {surface}\n  {stamp}\n\n  {stamp}\n  @subject:{subject}\n  @{id}\n  Scenario: Behavior of {id}\n    When the user acts\n    Then it works\n"
            ),
        );
    }
    let ledger = GitTier::new(local.join(".canon/ledger"));
    let at = Utc::now() - Duration::seconds(600);
    let by = |id: &str, role: &str| Actor::new(id, RoleId::parse(role).unwrap());
    for (change, subject) in [("add-engine", "engine"), ("half-done", "screen")] {
        let change_id = ChangeId::parse(change).unwrap();
        let envelope = Envelope::current(RecordKind::Change, at, by("importer", "planner"));
        ledger
            .write(&Change::new(
                envelope,
                change_id.clone(),
                "Seeded",
                "why",
                ChangeStatus::InProgress,
            ))
            .unwrap();
        let envelope = Envelope::current(RecordKind::Subject, at, by("canon", "implementer"));
        let subject = Subject::new(
            envelope,
            SubjectId::parse(subject).unwrap(),
            "Seeded",
            "s",
            "dev",
            SubjectStatus::Verifying,
            RoleId::parse("implementer").unwrap(),
        )
        .with_change_ids(vec![change_id]);
        ledger.write(&subject).unwrap();
        let brief = "## Why\n\nSeeded.\n\nApproved: Journey 2026-10-12 — \"go\"\n";
        write(&local, &format!(".canon/changes/{change}/brief.md"), brief);
        support::seed_approved_change_state(&local, change, brief);
    }
    ok(&local, None, &["inventory", "sync"]);
    record_evidence(&local, None, &[]);

    write(&local, "core/lib.rs", "pub fn engine(broken: bool) {}\n");
    git(&local, &["commit", "-qam", "break it"]);
    git(
        &local,
        &["commit", "-q", "--allow-empty", "-m", "and go on"],
    );
    let last = git(&local, &["rev-parse", "HEAD"]);

    // The server's folder: commits fetched, records and settings on disk, no branch checked out.
    git(&server, &["init", "-q", "-b", "main"]);
    let from = local.to_str().unwrap();
    git(
        &server,
        &["fetch", "-q", from, "main:refs/remotes/origin/main"],
    );
    for commit in [&first, &last, &squashed] {
        git(
            &local,
            &["update-ref", &format!("refs/canon/code/{commit}"), commit],
        );
    }
    git(
        &server,
        &["fetch", "-q", from, "refs/canon/code/*:refs/canon/code/*"],
    );
    copy_dir(&local.join(".canon"), &server.join(".canon"));
    std::fs::copy(local.join("canon.yaml"), server.join("canon.yaml")).unwrap();
    save_records(&server, &first);
    World {
        _dirs: dirs,
        local,
        server,
        first,
        last,
        squashed,
    }
}

/// `canon evidence add-all` for `core.engine.01`, with the report where it came with the call.
fn record_evidence(repo: &Path, commit: Option<&str>, more: &[&str]) {
    write(repo, "docs/report.xml", REPORT);
    let args = [
        "evidence",
        "add-all",
        "--report",
        "junit:docs/report.xml",
        "--role",
        "implementer",
    ];
    ok(repo, commit, &[&args[..], more].concat());
    std::fs::remove_dir_all(repo.join("docs")).unwrap();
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

/// The records as the next commit of [`RECORDS_REF`], the way a server saves them: no branch and no index is left.
fn save_records(server: &Path, parent: &str) {
    git(server, &["add", "-A", "--", ".canon", "canon.yaml"]);
    let tree = git(server, &["write-tree"]);
    let saved = git(
        server,
        &["commit-tree", &tree, "-p", parent, "-m", "records"],
    );
    git(server, &["update-ref", RECORDS_REF, &saved]);
    std::fs::remove_file(server.join(".git/index")).unwrap();
}

/// The bodies of the records of `kind` in the folder.
fn records(repo: &Path, kind: &str) -> Vec<Value> {
    let part = format!("kind={kind}");
    records::record_files(&repo.join(".canon"))
        .iter()
        .filter(|path| path.components().any(|c| c.as_os_str() == part.as_str()))
        .flat_map(|path| records::records_in(path))
        .collect()
}

fn link(world: &World, verb: &str, change: &str, url: &str) {
    ok(
        &world.server,
        Some(&world.first),
        &["changes", verb, change, "--url", url],
    );
}

/// Two calls about two commits run at the same time over one folder and do not see each other's commit.
#[test]
fn server_code_01_two_commits_are_judged_apart_at_the_same_time_with_no_product_file_on_disk() {
    let world = world();
    link(&world, "link", "add-engine", PULL_57);
    assert!(!world.server.join("core").exists());
    let start = |commit: &str| {
        command(
            &world.server,
            Some(commit),
            &["gate", "check", "--pull-request", "57", "--json"],
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn canon")
    };
    for _ in 0..3 {
        let (good, bad) = (start(&world.first), start(&world.last));
        let good = Judged::of(&good.wait_with_output().unwrap());
        let bad = Judged::of(&bad.wait_with_output().unwrap());
        assert_eq!(good.verdict(), (Some(0), "pass"), "{good:?}");
        assert_eq!(good.data["commit"], world.first.as_str());
        assert_eq!(bad.verdict(), (Some(1), "fail"), "{bad:?}");
        assert_eq!(bad.data["commit"], world.last.as_str());
        assert_eq!(bad.violations(), ["stale-evidence core.engine.01"]);
    }
    assert!(
        !world.server.join("core").exists(),
        "judging writes no product file"
    );
}

/// `--rev` names the commit as the environment does, and may not name another one.
#[test]
fn server_code_02_the_commit_can_be_an_argument() {
    let world = world();
    let judged = gate(&world.server, None, &["--rev", &world.last]);
    assert_eq!(judged.data["commit"], world.last.as_str(), "{judged:?}");
    assert!(
        judged
            .violations()
            .contains(&"stale-evidence core.engine.01".to_string()),
        "{judged:?}"
    );
    let refused = command(
        &world.server,
        Some(&world.first),
        &["gate", "check", "--rev", &world.last, "--json"],
    )
    .output()
    .unwrap();
    assert_eq!(refused.status.code(), Some(2));
    let body: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
}

/// A commit the server does not have says nothing about the code; one that a squash merge left behind is there.
#[test]
fn server_code_03_a_missing_commit_is_unverifiable_and_a_squashed_one_is_judged() {
    let world = world();
    link(&world, "link", "add-engine", PULL_57);
    let missing = gate(&world.server, Some(NOT_THERE), &["--pull-request", "57"]);
    assert_eq!(missing.verdict(), (Some(1), "unverifiable"), "{missing:?}");
    assert_eq!(missing.data["clean"], false);
    assert!(
        missing.data["reasons"][0]
            .as_str()
            .is_some_and(|why| why.contains(NOT_THERE)),
        "{missing:?}"
    );
    for commit in [&world.first, &world.squashed] {
        let judged = gate(&world.server, Some(commit), &["--pull-request", "57"]);
        assert_eq!(judged.verdict(), (Some(0), "pass"), "{commit}: {judged:?}");
    }
}

/// The verdict of a pull request stands on all evidence: a line that does not read may be the newest of a linked change.
#[test]
fn evidence_storage_16_evidence_that_does_not_read_passes_no_pull_request() {
    let world = world();
    link(&world, "link", "add-engine", PULL_57);
    let file = world
        .server
        .join(".canon/ledger/kind=evidence/month=2026-12/20261224t000000000z_0a1b2c3d.jsonl");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{").unwrap();
    let judged = gate(&world.server, Some(&world.first), &["--pull-request", "57"]);
    assert_eq!(judged.verdict(), (Some(1), "unverifiable"), "{judged:?}");
    std::fs::remove_file(&file).unwrap();
    let judged = gate(&world.server, Some(&world.first), &["--pull-request", "57"]);
    assert_eq!(judged.verdict(), (Some(0), "pass"), "{judged:?}");
}

/// A `git` ahead on the `PATH` that fails, saying neither yes nor no, when its arguments match the `case` pattern `when`,
/// and is the real one otherwise.
#[cfg(unix)]
fn git_that_fails(dir: &Path, when: &str) -> std::ffi::OsString {
    use std::os::unix::fs::PermissionsExt as _;

    let original = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&original)
        .map(|folder| folder.join("git"))
        .find(|path| path.is_file())
        .expect("git is on the PATH");
    let script = format!(
        "#!/bin/sh\ncase \" $* \" in\n  {when}) exit 128 ;;\nesac\nexec '{}' \"$@\"\n",
        real.display()
    );
    let wrapper = dir.join("git");
    std::fs::write(&wrapper, script).unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::join_paths(std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&original)))
        .unwrap()
}

/// Where git gives no answer about the commit of a record, whether it is asked about the commit itself or about what came
/// after it, a server says neither pass nor fail, and never pass: also where a stale cell is only listed
/// (`evidence-stale: warn`).
#[cfg(unix)]
#[test]
fn server_code_a_git_that_gives_no_answer_on_a_named_commit_is_unverifiable() {
    let world = world();
    link(&world, "link", "add-engine", PULL_57);
    // one commit after the evidence: other code, and still within the ceiling
    let at = git(&world.server, &["rev-parse", &format!("{}~1", world.last)]);
    let judged = gate(&world.server, Some(&at), &["--pull-request", "57"]);
    assert_eq!(judged.verdict(), (Some(0), "pass"), "{judged:?}");

    let first = &world.first;
    for level in ["error", "warn"] {
        policy::put(
            &world.server,
            POLICY.replace(
                "evidence-stale: { level: error",
                &format!("evidence-stale: {{ level: {level}"),
            ),
        );
        if level == "warn" {
            // git answers, and the cell that is two commits behind is only listed
            let listed = gate(&world.server, Some(&world.last), &["--pull-request", "57"]);
            assert_eq!(listed.verdict(), (Some(0), "pass"), "{listed:?}");
        }
        for when in [
            format!("*\" merge-base --is-ancestor {first} \"*"),
            format!("*\" rev-list --count {first}..\"*"),
        ] {
            let bin = TempDir::new().unwrap();
            let out = command(
                &world.server,
                Some(&at),
                &["gate", "check", "--pull-request", "57", "--json"],
            )
            .env("PATH", git_that_fails(bin.path(), &when))
            .output()
            .expect("spawn canon");
            let judged = Judged::of(&out);
            let asked = format!("{level}, {when}: {judged:?}");
            assert_eq!(judged.verdict(), (Some(1), "unverifiable"), "{asked}");
            assert_eq!(judged.data["clean"], false, "{asked}");
            assert_eq!(
                judged.violations(),
                ["stale-evidence core.engine.01"],
                "{asked}"
            );
            assert!(
                judged.data["reasons"][0]
                    .as_str()
                    .is_some_and(|why| why.contains("git gave no answer")),
                "{asked}"
            );
        }
    }
}

/// Evidence on a commit the server does not have keeps its verdict, as in a clone that lacks it, and the gate says that
/// it could not be checked: a repository that squashes and deletes branches stays green when it moves to a server.
#[test]
fn server_code_04_evidence_on_a_commit_the_server_does_not_have_is_warned_about_and_not_stale() {
    let world = world();
    link(&world, "link", "add-engine", PULL_57);
    // The same evidence, on code only its author has.
    git(
        &world.local,
        &["checkout", "-q", "-b", "mine", &world.first],
    );
    write(&world.local, "core/lib.rs", "pub fn mine() {}\n");
    git(&world.local, &["commit", "-qam", "not pushed"]);
    let unpushed = git(&world.local, &["rev-parse", "HEAD"]);
    std::fs::remove_dir_all(world.local.join(".canon/ledger")).unwrap();
    copy_dir(
        &world.server.join(".canon/ledger"),
        &world.local.join(".canon/ledger"),
    );
    record_evidence(&world.local, None, &[]);
    copy_dir(
        &world.local.join(".canon/ledger"),
        &world.server.join(".canon/ledger"),
    );

    let judged = gate(&world.server, Some(&world.first), &["--pull-request", "57"]);
    assert_eq!(judged.verdict(), (Some(0), "pass"), "{judged:?}");
    let warned = judged.data["advisories"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|advisory| advisory["kind"] == "staleness_unresolvable")
        .unwrap_or_else(|| panic!("no warning: {judged:?}"));
    // the sentence names the record and the commit, so that the reader can look for that commit; a record's name is
    // the digest of its line
    let body = records(&world.server, "evidence")
        .into_iter()
        .find(|body| body["evidence_sha"] == unpushed.as_str())
        .expect("the evidence on the commit nobody pushed");
    let record = canon_store::partition::content_digest(&body);
    let message = warned["message"].as_str().unwrap();
    let named = format!(
        "base_missing 1): `core.engine.01` (record {record}, commit {})",
        &unpushed[..8]
    );
    assert!(message.contains(&named), "{named} is not in: {message}");
    assert_eq!(
        warned["items"][1],
        format!("base_missing: core.engine.01 record {record} commit {unpushed}"),
        "{warned}"
    );
}

/// The settings a server keeps in the folder are no code: saving them makes no evidence stale, and a record made there
/// carries the commit and the code tree a clone at that commit records.
#[test]
fn server_code_05_an_edited_canon_yaml_leaves_the_code_clean_and_the_tree_id_is_the_one_of_local_mode()
 {
    let world = world();
    link(&world, "link", "add-engine", PULL_57);
    let config = std::fs::read_to_string(world.server.join("canon.yaml")).unwrap();
    write(
        &world.server,
        "canon.yaml",
        &format!("# saved in the dashboard\n{config}"),
    );
    let judged = gate(&world.server, Some(&world.first), &["--pull-request", "57"]);
    assert_eq!(judged.verdict(), (Some(0), "pass"), "{judged:?}");

    let bound = |repo: &Path| -> BTreeSet<(String, String)> {
        records(repo, "evidence")
            .iter()
            .map(|record| {
                (
                    record["evidence_sha"].to_string(),
                    record["code_tree"].to_string(),
                )
            })
            .collect()
    };
    let in_a_clone = bound(&world.local);
    assert_eq!(in_a_clone.len(), 1, "{in_a_clone:?}");
    // under another session, so that it is another record and not the clone's one said again
    record_evidence(
        &world.server,
        Some(&world.first),
        &["--session", "sess-again"],
    );
    let made: Vec<Value> = records(&world.server, "evidence")
        .into_iter()
        .filter(|record| record["actor"]["session_id"] == "sess-again")
        .collect();
    assert_eq!(made.len(), 1, "{made:?}");
    assert_eq!(
        (
            made[0]["evidence_sha"].to_string(),
            made[0]["code_tree"].to_string()
        ),
        *in_a_clone.iter().next().unwrap()
    );
    assert!(
        in_a_clone
            .iter()
            .all(|(sha, tree)| sha.contains(&world.first) && tree != "null"),
        "{in_a_clone:?}"
    );
}

/// A finding that cites a line quotes it from the commit under review.
#[test]
fn server_code_06_a_cited_line_is_read_from_the_commit() {
    let world = world();
    for (seq, commit, line) in [
        ("1", &world.first, "pub fn engine() {}"),
        ("2", &world.last, "pub fn engine(broken: bool) {}"),
    ] {
        ok(
            &world.server,
            Some(commit),
            &[
                "findings",
                "create",
                "--change",
                "add-engine",
                "--round",
                "1",
                "--seq",
                seq,
                "--severity",
                "note",
                "--actor",
                "reviewer-2",
                "--summary",
                "look here",
                "--file-ref",
                "core/lib.rs:1",
                "--promote",
            ],
        );
        assert!(
            records(&world.server, "finding")
                .iter()
                .any(|finding| finding.to_string().contains(line)),
            "{commit} has the line `{line}`"
        );
    }
}

/// The whole repository is red because of `half-done`; a pull request of `add-engine` is not.
#[test]
fn server_code_07_another_changes_gap_does_not_show() {
    let world = world();
    link(&world, "link", "add-engine", PULL_57);
    link(
        &world,
        "link",
        "half-done",
        "https://github.com/acme/app/pull/58",
    );
    let whole = gate(&world.server, Some(&world.first), &[]);
    assert_eq!(whole.verdict(), (Some(1), "fail"), "{whole:?}");
    let gap = "app.screen.01";
    assert!(whole.violations().iter().any(|v| v.contains(gap)));

    let own = gate(&world.server, Some(&world.first), &["--pull-request", "57"]);
    assert_eq!(own.verdict(), (Some(0), "pass"), "{own:?}");
    let said = own.data.to_string();
    for of_the_other in [gap, "half-done", "screen"] {
        assert!(!said.contains(of_the_other), "{of_the_other}: {own:?}");
    }

    let other = gate(&world.server, Some(&world.first), &["--pull-request", "58"]);
    assert_eq!(other.verdict(), (Some(1), "fail"), "{other:?}");
    let held = other.violations();
    assert!(
        !held.is_empty() && held.iter().all(|v| v.contains(gap)),
        "{other:?}"
    );
}

/// What a linked change says could not be read, so its pull request is neither clean nor without a change.
#[test]
fn server_code_08_a_linked_change_that_cannot_be_read_is_unverifiable() {
    let broken_link = world();
    link(&broken_link, "link", "add-engine", PULL_57);
    write(
        &broken_link.server,
        ".canon/changes/add-engine/links.json",
        "{ not json",
    );
    let broken_record = world();
    link(&broken_record, "link", "add-engine", PULL_57);
    write(
        &broken_record.server,
        ".canon/ledger/kind=finding/change=add-engine/add-engine_1_1_00000000.json",
        "{ not json",
    );
    for world in [broken_link, broken_record] {
        let judged = gate(&world.server, Some(&world.first), &["--pull-request", "57"]);
        assert_eq!(judged.verdict(), (Some(1), "unverifiable"), "{judged:?}");
        assert_eq!(judged.data["clean"], false);
        assert_ne!(judged.data["reasons"], Value::Null);
    }
}

/// Nobody reviews a saved setting or a removed link on a server, so the answer names them; a check that has nothing left
/// to judge because the change was unlinked says that.
#[test]
fn server_code_09_what_moved_since_the_approval_is_named_and_an_unlinked_change_too() {
    let world = world();
    let none = gate(&world.server, Some(&world.first), &["--pull-request", "57"]);
    assert_eq!(none.verdict(), (Some(0), "none"), "{none:?}");
    assert_eq!(none.data["pullRequest"]["unlinked"], serde_json::json!([]));

    link(&world, "link", "add-engine", PULL_57);
    let config = std::fs::read_to_string(world.server.join("canon.yaml")).unwrap();
    let read: Value = serde_json::from_str(&ok(
        &world.server,
        Some(&world.first),
        &["texts", "get", "canon.yaml", "--json"],
    ))
    .unwrap();
    ok(
        &world.server,
        Some(&world.first),
        &[
            "texts",
            "put",
            "canon.yaml",
            "--content",
            &format!("# saved\n{config}"),
            "--expected",
            read["data"]["sha256"].as_str().unwrap(),
        ],
    );
    let moved = |judged: &Judged| -> Vec<String> {
        judged.data["pullRequest"]["movedSinceApproval"]
            .as_array()
            .unwrap()
            .iter()
            .map(|moved| {
                assert_eq!(moved["approvalOf"], "add-engine");
                assert_eq!(moved["write"]["actor"], "canon");
                moved["write"]["kind"].as_str().unwrap().to_string()
            })
            .collect()
    };
    let linked = gate(&world.server, Some(&world.first), &["--pull-request", "57"]);
    assert_eq!(linked.verdict(), (Some(0), "pass"), "{linked:?}");
    assert_eq!(moved(&linked), ["link", "settings"]);

    link(&world, "unlink", "add-engine", PULL_57);
    let unlinked = gate(&world.server, Some(&world.first), &["--pull-request", "57"]);
    assert_eq!(unlinked.verdict(), (Some(0), "none"), "{unlinked:?}");
    assert_eq!(
        unlinked.data["pullRequest"]["unlinked"],
        serde_json::json!(["add-engine"])
    );
    assert_eq!(moved(&unlinked), ["unlink"]);
    let said = ok(
        &world.server,
        Some(&world.first),
        &["gate", "check", "--pull-request", "57"],
    );
    assert!(
        said.contains("nothing was judged") && said.contains("not any more: `add-engine`"),
        "{said}"
    );
}

/// Pull request numbers repeat between repositories. A link that is not counted is said, because a repository that was
/// renamed keeps its old URLs and its pull requests would else have nothing judged without a word.
#[test]
fn server_code_11_a_link_to_another_repositorys_pull_request_is_named_and_not_judged() {
    let world = world();
    let elsewhere = "https://github.com/acme/other/pull/57";
    link(&world, "link", "half-done", elsewhere);
    let not_counted = serde_json::json!([{ "change": "half-done", "url": elsewhere }]);
    let args = ["--pull-request", "Acme/App#57"];
    let none = gate(&world.server, Some(&world.first), &args);
    assert_eq!(none.verdict(), (Some(0), "none"), "{none:?}");
    assert_eq!(none.data["pullRequest"]["notCounted"], not_counted);

    link(&world, "link", "add-engine", PULL_57);
    for asked in ["Acme/App#57", PULL_57] {
        let judged = gate(
            &world.server,
            Some(&world.first),
            &["--pull-request", asked],
        );
        assert_eq!(judged.verdict(), (Some(0), "pass"), "{judged:?}");
        assert_eq!(
            judged.data["pullRequest"]["changes"],
            serde_json::json!(["add-engine"])
        );
        assert_eq!(judged.data["pullRequest"]["notCounted"], not_counted);
    }
}

#[test]
fn server_code_12_a_bare_number_that_two_repositories_carry_is_refused() {
    let world = world();
    link(&world, "link", "add-engine", PULL_57);
    link(
        &world,
        "link",
        "half-done",
        "https://github.com/acme/other/pull/57",
    );
    let refused = command(
        &world.server,
        Some(&world.first),
        &["gate", "check", "--pull-request", "57", "--json"],
    )
    .output()
    .unwrap();
    assert_eq!(refused.status.code(), Some(2));
    let body: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("acme/app") && message.contains("acme/other"),
        "{message}"
    );
}

/// Without the two variables and the new arguments the answer has none of the new members.
#[test]
fn server_code_10_local_mode_answers_as_before() {
    let world = world();
    git(&world.local, &["checkout", "-q", &world.first]);
    let judged = gate(&world.local, None, &[]);
    for member in ["verdict", "commit", "reasons", "pullRequest"] {
        assert_eq!(judged.data.get(member), None, "{judged:?}");
    }
    assert_eq!(judged.exit, Some(1));
}

/// `docs/plans/login.md`, a plan of one task, committed in the product and fetched by the server: its commit. The
/// server's folder has the setting that names the plans, and no plan.
fn plan(world: &World) -> String {
    let config = std::fs::read_to_string(world.local.join("canon.yaml")).unwrap();
    let sources = "  sources:\n    - dialect: superpowers\n      root: docs/plans\n";
    let config = config.replacen("  sources: []\n", sources, 1);
    assert!(config.contains(sources), "{config}");
    write(&world.local, "canon.yaml", &config);
    write(
        &world.local,
        "docs/plans/login.md",
        "# Login\n\n**Goal:** People sign in.\n\n### Task 1: The form\n\n- [ ] **Step 1:** Draw it\n",
    );
    git(&world.local, &["add", "docs", "canon.yaml"]);
    git(&world.local, &["commit", "-qm", "the plan"]);
    let planned = git(&world.local, &["rev-parse", "HEAD"]);
    let from = world.local.to_str().unwrap();
    let kept = format!("main:refs/canon/code/{planned}");
    git(&world.server, &["fetch", "-q", from, &kept]);
    write(&world.server, "canon.yaml", &config);
    planned
}

/// The exit status and the error code of `canon <args> --json`.
fn answer(repo: &Path, commit: Option<&str>, args: &[&str]) -> (Option<i32>, String) {
    let out = command(repo, commit, args)
        .arg("--json")
        .output()
        .expect("spawn canon");
    let body: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("not JSON ({e}): {}", text(&out.stderr)));
    let code = body["error"]["code"].as_str().unwrap_or("none").to_string();
    (out.status.code(), code)
}

const ADD_FOR_TASK: [&str; 10] = [
    "evidence",
    "add",
    "--task",
    "login#1",
    "--class",
    "test-run",
    "--ref",
    "cargo test",
    "--role",
    "implementer",
];

#[test]
fn server_code_13_evidence_for_a_task_of_a_plan_document_is_recorded_on_a_server() {
    let world = world();
    let planned = plan(&world);
    for (repo, commit) in [
        (&world.local, None),
        (&world.server, Some(planned.as_str())),
    ] {
        assert_eq!(
            answer(repo, commit, &ADD_FOR_TASK),
            (Some(0), "none".to_string()),
            "{commit:?}"
        );
        // Plans of this form have no row to mark.
        assert_eq!(
            answer(repo, commit, &["tasks", "done", "1", "--parent", "login"]),
            (Some(2), "TASK_UNSUPPORTED".to_string()),
            "{commit:?}"
        );
    }
    assert!(!world.server.join("docs").exists());
}

/// A folder of plans among the records is no part of the product's commit, however the setting spells it.
#[test]
fn server_code_13_a_plan_among_the_records_is_read_from_the_records() {
    let world = world();
    plan(&world);
    let config = std::fs::read_to_string(world.server.join("canon.yaml")).unwrap();
    let document = std::fs::read_to_string(world.local.join("docs/plans/login.md")).unwrap();
    write(&world.server, ".canon/plans/login.md", &document);
    for root in [".canon/plans", "./.canon/plans"] {
        let spelled = config.replacen("root: docs/plans", &format!("root: {root}"), 1);
        write(&world.server, "canon.yaml", &spelled);
        assert_eq!(
            answer(
                &world.server,
                Some(&world.last),
                &["tasks", "done", "1", "--parent", "login"]
            ),
            (Some(2), "TASK_UNSUPPORTED".to_string()),
            "{root}"
        );
    }
}

#[test]
fn server_code_14_a_task_is_not_found_in_a_commit_without_its_plan_document() {
    let world = world();
    plan(&world);
    let before = git(&world.server, &["status", "--short", "-uall"]);
    assert_eq!(
        answer(&world.server, Some(&world.last), &ADD_FOR_TASK),
        (Some(2), "TASK_NOT_FOUND".to_string())
    );
    assert_eq!(
        git(&world.server, &["status", "--short", "-uall"]),
        before,
        "a refused call writes nothing"
    );
    // A checkout that has the plan answers of the commit too, not of its own files.
    assert_eq!(
        answer(&world.local, Some(&world.last), &ADD_FOR_TASK),
        (Some(2), "TASK_NOT_FOUND".to_string())
    );
}

/// change.replaced.04: on a server the replacement is recorded with the commit of the call, and the gate of a pull request
/// judges the replaced change as before.
#[test]
fn change_replaced_04_a_server_records_it_and_judges_the_replaced_change_as_before() {
    let world = world();
    link(&world, "link", "add-engine", PULL_57);
    let served = |args: &[&str]| {
        let out = command(&world.server, Some(&world.first), args)
            .env("CANON_SERVED", "1")
            .output()
            .expect("spawn canon");
        assert!(
            out.status.success(),
            "canon {args:?}: {}{}",
            text(&out.stdout),
            text(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).expect("an envelope")["data"].clone()
    };
    let check = ["gate", "check", "--pull-request", "57", "--json"];
    let before = served(&check);
    served(&[
        "changes",
        "link",
        "add-engine",
        "--replaced-by",
        "half-done",
        "--reason",
        "the screen rebuilds the engine",
        "--actor",
        "impl",
        "--session",
        "s1",
        "--json",
    ]);
    let shown = served(&["changes", "get", "add-engine", "--json"]);
    assert_eq!(shown["replacedBy"][0]["change"], "half-done", "{shown}");
    let other = served(&["changes", "get", "half-done", "--json"]);
    assert_eq!(other["replaces"][0]["change"], "add-engine", "{other}");

    let after = served(&check);
    assert_eq!(
        before["pullRequest"]["changes"],
        serde_json::json!(["add-engine"]),
        "{before}"
    );
    assert!(before["verdict"].is_string(), "{before}");
    for member in ["verdict", "violations"] {
        assert_eq!(after[member], before[member], "{member}: {after}");
    }
    assert_eq!(
        after["pullRequest"]["changes"], before["pullRequest"]["changes"],
        "{after}"
    );
    // The replacement is one more write since the approval, as any link is.
    let moved = |judged: &Value| -> Vec<String> {
        judged["pullRequest"]["movedSinceApproval"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|moved| moved["write"]["target"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(moved(&before), [PULL_57]);
    assert_eq!(moved(&after), [PULL_57, "replacedBy:half-done"]);
}
