//! `canon-0-35-plan-jcs` (atip/1 1.2 spec 12.4-12.8): the digest of a destructive plan is `sha256:` and the SHA-256 of the
//! JCS of `{effects, inputs}`, a commit holds the repository write lock, and the `purge` preview lists its audit line.
//! Behaviour through the built `canon` binary (exit codes, JSON, what is and is not written). Each test names the scenario
//! it proves (`atip.planjcs.NN`).

#[path = "support/hermetic.rs"]
mod hermetic;
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use canon_model::envelope::{Actor, Envelope, RecordKind};
use canon_model::ids::{RoleId, RunId};
use canon_model::records::{Run, RunStatus, Trajectory};
use canon_model::{Subject, SubjectId, SubjectStatus};
use canon_store::file_lock::FileLock;
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::Fixture;

const LOCK: &str = ".canon/repo-write.lock";

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not one JSON document ({e}): {}", text(out)))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "maintenance.auto=false",
            "-c",
            "gc.auto=0",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Every file under `root` but `.git`: path to bytes.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                out.insert(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    out
}

fn canon_in(root: &Path, args: &[String], env: &[(String, String)]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .current_dir(root)
        .env_remove("CANON_ROLE")
        .env_remove("CANON_TEST_REPO_LOCK_WAIT_MS")
        .env_remove("CANON_TEST_HOLD_AFTER_RUN_MS")
        .env("CANON_ACTOR", "canon");
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().expect("spawn canon")
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(ToString::to_string).collect()
}

fn init_repo(dir: &Path, with_git: bool) {
    if with_git {
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "seed"]);
    }
    let out = canon_in(
        dir,
        &words(&["init", "--no-harness", "--no-agents-md", "--no-policy"]),
        &[],
    );
    assert!(out.status.success(), "{}", text(&out));
    if with_git {
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "init"]);
    }
}

fn actor() -> Actor {
    Actor::new("test-agent", RoleId::parse("implementer").unwrap())
}

/// One destructive command with something to do, and a change under its plan that leaves its effects alone.
struct Case {
    leaf: &'static str,
    root: PathBuf,
    /// The arguments of the preview, without `--json`.
    args: Vec<String>,
    env: Vec<(String, String)>,
    /// A change to what the plan read that makes no effect appear or go (`None` for the commands that have none to make).
    change: Option<Box<dyn Fn()>>,
    _keep: Vec<Box<dyn std::any::Any>>,
}

impl Case {
    fn run(&self, extra: &[&str]) -> Output {
        let mut args = self.args.clone();
        args.extend(extra.iter().map(ToString::to_string));
        args.push("--json".to_string());
        canon_in(&self.root, &args, &self.env)
    }

    fn preview(&self) -> Value {
        let out = self.run(&[]);
        assert_eq!(out.status.code(), Some(0), "{}: {}", self.leaf, text(&out));
        json_of(&out)
    }

    fn commit_with(&self, digest: &str) -> Output {
        self.run(&["--commit", &format!("--plan-digest={digest}")])
    }

    fn leaf_words(&self) -> Vec<&str> {
        self.leaf.split(' ').collect()
    }
}

fn old_trajectories(fixture: &Fixture) {
    fixture.plant_trajectory_in_git(Utc::now() - chrono::Duration::days(5), 0.1);
    fixture.plant_trajectory_in_git(Utc::now() - chrono::Duration::days(4), 0.2);
}

fn purge_case() -> Case {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.root.path().join(".canon/learn")).unwrap();
    old_trajectories(&fixture);
    let root = fixture.root.path().to_path_buf();
    let cutoff = (Utc::now() - chrono::Duration::days(1)).to_rfc3339();
    let env: Vec<(String, String)> = Vec::new();
    let change_root = root.clone();
    // A record newer than the cutoff: not in the removal set, so no effect appears, but the plan read it.
    let change: Box<dyn Fn()> = Box::new(move || {
        let git = GitTier::new(change_root.join(".canon/ledger"));
        git.write(&Trajectory::new(
            Envelope::new(1, RecordKind::Trajectory, Utc::now(), actor()),
            RunId::new(),
            None,
            None,
            None,
            None,
            Some(0.9),
        ))
        .unwrap();
    });
    Case {
        leaf: "purge",
        root,
        args: words(&["purge", "--kind", "trajectory", "--before", &cutoff]),
        env,
        change: Some(change),
        _keep: vec![Box::new(fixture)],
    }
}

/// The same purge over Run records: two before the cutoff, one after, so the preview deletes two and the newer run stays.
fn purge_runs_case() -> Case {
    let fixture = Fixture::new();
    let store = canon_store::store::Store::new(fixture.root.path(), false);
    let run_at = |at: chrono::DateTime<Utc>| {
        Run::new(
            Envelope::new(1, RecordKind::Run, at, actor()),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            at,
            Some(at),
        )
    };
    store
        .persist(&run_at(Utc::now() - chrono::Duration::days(5)))
        .unwrap();
    store
        .persist(&run_at(Utc::now() - chrono::Duration::days(4)))
        .unwrap();
    store.persist(&run_at(Utc::now())).unwrap();
    let root = fixture.root.path().to_path_buf();
    let cutoff = (Utc::now() - chrono::Duration::days(1)).to_rfc3339();
    Case {
        leaf: "purge",
        root,
        args: words(&["purge", "--kind", "run", "--before", &cutoff]),
        env: vec![],
        change: None,
        _keep: vec![Box::new(fixture)],
    }
}

fn compact_case() -> Case {
    let fixture = Fixture::new();
    let git = GitTier::new(fixture.git_root());
    let role = RoleId::parse("implementer").unwrap();
    // Three versions of one subject: a record is superseded by the next one of its key, and an append moves it to the archive.
    for (offset, title) in [(20, "Seeded one"), (10, "Seeded two"), (5, "Seeded three")] {
        let envelope = Envelope::new(
            1,
            RecordKind::Subject,
            Utc::now() - chrono::Duration::seconds(offset),
            actor(),
        );
        git.write(&Subject::new(
            envelope,
            SubjectId::parse("demo-subject").unwrap(),
            title,
            "s",
            "dev",
            SubjectStatus::Verifying,
            role.clone(),
        ))
        .unwrap();
    }
    // A ledger written before 0.23: every version in the ledger, the archive empty.
    let archive = fixture.root.path().join(".canon/archive");
    let mut stack = vec![archive.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let target = fixture
                    .git_root()
                    .join(path.strip_prefix(&archive).unwrap());
                std::fs::create_dir_all(target.parent().unwrap()).unwrap();
                std::fs::rename(&path, &target).unwrap();
            }
        }
    }
    let root = fixture.root.path().to_path_buf();
    let change_root = root.clone();
    // A trajectory is not a kind the archive keeps one file for: a new one changes what the pass read, and no effect.
    let change: Box<dyn Fn()> = Box::new(move || {
        let git = GitTier::new(change_root.join(".canon/ledger"));
        git.write(&Trajectory::new(
            Envelope::new(1, RecordKind::Trajectory, Utc::now(), actor()),
            RunId::new(),
            None,
            None,
            None,
            None,
            Some(0.8),
        ))
        .unwrap();
    });
    Case {
        leaf: "ledger compact",
        root,
        args: words(&["ledger", "compact"]),
        env: Vec::new(),
        change: Some(change),
        _keep: vec![Box::new(fixture)],
    }
}

/// `artifacts prune` with one blob no record binds: an evidence record added after the preview (it binds no blob) is something the plan read, and leaves its
/// effects alone.
fn prune_case() -> Case {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    init_repo(&root, true);
    let setup = |args: &[&str]| {
        let out = canon_in(&root, &words(args), &[]);
        assert!(out.status.success(), "{args:?}: {}", text(&out));
    };
    setup(&[
        "scenarios",
        "create",
        "--id",
        "auth.login.01",
        "--title",
        "A user signs in",
        "--case",
        "happy",
    ]);
    setup(&["inventory", "sync"]);
    let bytes: &[u8] = br#"{"checks":15}"#;
    let blobs = root.join(".canon/artifacts/sha256");
    std::fs::create_dir_all(&blobs).unwrap();
    std::fs::write(blobs.join(sha256_hex(bytes)), bytes).unwrap();
    let change_root = root.clone();
    let change: Box<dyn Fn()> = Box::new(move || {
        let out = canon_in(
            &change_root,
            &words(&[
                "evidence",
                "add",
                "--scenario",
                "auth.login.01",
                "--project",
                "root",
                "--class",
                "test-run",
                "--ref",
                "r",
                "--role",
                "implementer",
            ]),
            &[],
        );
        assert!(out.status.success(), "{}", text(&out));
    });
    Case {
        leaf: "artifacts prune",
        root,
        args: words(&["artifacts", "prune"]),
        env: Vec::new(),
        change: Some(change),
        _keep: vec![Box::new(dir)],
    }
}

/// A git repo set up by `canon init` that lacks one of the managed `.gitignore` lines, so a migrate has one rewrite to make.
fn gitignore_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    init_repo(dir.path(), true);
    let gitignore = std::fs::read_to_string(dir.path().join(".gitignore")).unwrap();
    assert!(gitignore.contains(".canon/index/\n"), "{gitignore}");
    std::fs::write(
        dir.path().join(".gitignore"),
        gitignore.replace(".canon/index/\n", ""),
    )
    .unwrap();
    git(dir.path(), &["add", "-A"]);
    git(
        dir.path(),
        &["commit", "-q", "-m", "drop a managed gitignore line"],
    );
    dir
}

fn migrate_case() -> Case {
    let dir = gitignore_repo();
    let root = dir.path().to_path_buf();
    let change_root = root.clone();
    // The same rewrite, over a file with one more line: the digest of what the plan read changes, its effects do not.
    let change: Box<dyn Fn()> = Box::new(move || {
        let mut text = std::fs::read_to_string(change_root.join(".gitignore")).unwrap();
        text.push_str("# a line the plan did not list\n");
        std::fs::write(change_root.join(".gitignore"), text).unwrap();
        git(&change_root, &["add", "-A"]);
        git(
            &change_root,
            &["commit", "-q", "-m", "a line in .gitignore"],
        );
    });
    Case {
        leaf: "migrate",
        root,
        args: words(&["migrate"]),
        env: Vec::new(),
        change: Some(change),
        _keep: vec![Box::new(dir)],
    }
}

fn revert_case() -> Case {
    let dir = gitignore_repo();
    let root = dir.path().to_path_buf();
    let previewed = canon_in(&root, &words(&["migrate", "--json"]), &[]);
    assert!(previewed.status.success(), "{}", text(&previewed));
    let digest = json_of(&previewed)["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    let committed = canon_in(
        &root,
        &words(&[
            "migrate",
            "--commit",
            &format!("--plan-digest={digest}"),
            "--json",
        ]),
        &[],
    );
    assert!(committed.status.success(), "{}", text(&committed));
    Case {
        leaf: "migrate-revert",
        root,
        args: words(&["migrate-revert"]),
        env: Vec::new(),
        change: None,
        _keep: vec![Box::new(dir)],
    }
}

fn cases() -> Vec<Case> {
    vec![
        purge_case(),
        prune_case(),
        migrate_case(),
        revert_case(),
        compact_case(),
    ]
}

fn is_digest(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn next_argv(body: &Value) -> Vec<String> {
    let step = &body["meta"]["next"][0];
    let arguments = step["arguments"]
        .as_object()
        .unwrap_or_else(|| panic!("no meta.next[0]: {body}"));
    atip::Step::new(
        step["operation"].as_str().expect("operation"),
        arguments.clone(),
    )
    .to_argv()
}

/// atip.planjcs.01: the preview gives `sha256:` and 64 lower-case hex digits, the same plan the same digest; the call in
/// `meta.next[0]` commits it.
#[test]
fn atip_planjcs_01_the_preview_digest_is_prefixed_and_stable_and_its_next_call_commits() {
    for case in cases() {
        let first = case.preview();
        let digest = first["data"]["planDigest"].as_str().unwrap().to_string();
        assert!(is_digest(&digest), "{}: {digest}", case.leaf);
        assert_eq!(first["data"]["committed"], false, "{first}");
        assert_eq!(
            case.preview()["data"]["planDigest"],
            digest.as_str(),
            "{}: the same plan has the same digest",
            case.leaf
        );

        let argv = next_argv(&first);
        assert!(
            argv.contains(&"--commit".to_string())
                && argv.contains(&format!("--plan-digest={digest}"))
                && argv.last().is_some_and(|word| word == "--json"),
            "{}: {argv:?}",
            case.leaf
        );
        let before = tree(&case.root);
        let done = canon_in(&case.root, &argv, &case.env);
        assert_eq!(
            done.status.code(),
            Some(0),
            "{}: {}",
            case.leaf,
            text(&done)
        );
        let body = json_of(&done);
        assert_eq!(body["data"]["committed"], true, "{}: {body}", case.leaf);
        assert_eq!(body["data"]["planDigest"], digest.as_str(), "{body}");
        assert_ne!(
            tree(&case.root),
            before,
            "{}: the commit made its effects",
            case.leaf
        );
    }
}

/// atip.planjcs.02: a digest without the prefix and one that differs in one character are PLAN_STALE.
#[test]
fn atip_planjcs_02_an_unprefixed_digest_and_a_changed_character_are_plan_stale_and_change_nothing()
{
    for case in cases() {
        let digest = case.preview()["data"]["planDigest"]
            .as_str()
            .unwrap()
            .to_string();
        let hex = digest.strip_prefix("sha256:").unwrap();
        let last = hex.chars().last().unwrap();
        let flipped = format!(
            "sha256:{}{}",
            &hex[..hex.len() - 1],
            if last == '0' { '1' } else { '0' }
        );
        for (what, given) in [
            ("without the prefix", hex.to_string()),
            ("one character changed", flipped),
        ] {
            let before = tree(&case.root);
            let out = case.commit_with(&given);
            assert_eq!(
                out.status.code(),
                Some(2),
                "{} {what}: {}",
                case.leaf,
                text(&out)
            );
            let body = json_of(&out);
            assert_eq!(body["error"]["code"], "PLAN_STALE", "{body}");
            assert_eq!(body["error"]["field"], "/planDigest", "{body}");
            assert_eq!(
                tree(&case.root),
                before,
                "{} {what}: nothing was changed",
                case.leaf
            );
            let next = next_argv(&body);
            assert!(
                next.iter()
                    .all(|word| word != "--commit" && !word.starts_with("--plan-digest")),
                "{}: meta.next[0] is the preview: {next:?}",
                case.leaf
            );
            assert_eq!(
                next[..case.leaf_words().len()],
                case.leaf_words(),
                "{next:?}"
            );
        }
    }
}

/// atip.planjcs.03: the digest is the SHA-256 of the JCS of `{effects, inputs: {arguments, reads}}`.
#[test]
fn atip_planjcs_03_the_digest_is_the_sha256_of_the_jcs_of_the_effects_and_the_inputs() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.root.path().join(".canon/learn")).unwrap();
    let root = fixture.root.path();
    let yaml = std::fs::read(root.join("canon.yaml")).unwrap();
    let out = canon_in(
        root,
        &words(&[
            "purge",
            "--kind",
            "trajectory",
            "--before",
            "2020-01-01",
            "--json",
        ]),
        &[],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let body = json_of(&out);
    // Nothing is old enough to delete: the plan lists no effect.
    let effects = body["data"]["effects"].clone();
    assert!(effects.as_array().unwrap().is_empty(), "{body}");
    let nothing = format!("sha256:{}", sha256_hex(b""));
    let plan = json!({
        "effects": effects,
        "inputs": {
            "arguments": {"before": "2020-01-01", "kind": "trajectory"},
            "reads": {"canon.yaml": format!("sha256:{}", sha256_hex(&yaml)), "learn-records": nothing, "records": nothing}
        }
    });
    let canonical = atip::jcs::to_string(&plan).unwrap();
    assert_eq!(
        body["data"]["planDigest"],
        format!("sha256:{}", sha256_hex(canonical.as_bytes())).as_str(),
        "{canonical}\n{body}"
    );

    // The effects are in the digest: one record to purge is another digest, and recomputed by hand it is that one.
    fixture.plant_trajectory_in_git(Utc::now() - chrono::Duration::days(5), 0.1);
    let with_one = json_of(&canon_in(
        root,
        &words(&[
            "purge",
            "--kind",
            "trajectory",
            "--before",
            "2020-01-01",
            "--json",
        ]),
        &[],
    ));
    assert_eq!(
        with_one["data"]["effects"], body["data"]["effects"],
        "the record is newer than the cutoff: not an effect"
    );
    assert_ne!(
        with_one["data"]["planDigest"], body["data"]["planDigest"],
        "but the plan read it: the digest changed"
    );
}

/// atip.planjcs.04: the same arguments and inputs commit; one argument changed is another digest, and a digest of another
/// call is PLAN_STALE.
#[test]
fn atip_planjcs_04_the_arguments_are_in_the_digest() {
    let case = purge_case();
    let first = case.preview();
    let digest = first["data"]["planDigest"].as_str().unwrap().to_string();
    // Another cutoff: another argument, the same records, the same effects.
    let other_cutoff = (Utc::now() - chrono::Duration::days(2)).to_rfc3339();
    let mut other_args = case.args.clone();
    *other_args.last_mut().unwrap() = other_cutoff;
    let other = |extra: &[&str]| {
        let mut args = other_args.clone();
        args.extend(extra.iter().map(ToString::to_string));
        args.push("--json".to_string());
        canon_in(&case.root, &args, &case.env)
    };
    let other_preview = json_of(&other(&[]));
    assert_ne!(
        other_preview["data"]["planDigest"], first["data"]["planDigest"],
        "one argument changed: another digest"
    );

    let before = tree(&case.root);
    let wrong = other(&["--commit", &format!("--plan-digest={digest}")]);
    assert_eq!(wrong.status.code(), Some(2), "{}", text(&wrong));
    assert_eq!(json_of(&wrong)["error"]["code"], "PLAN_STALE");
    assert_eq!(
        tree(&case.root),
        before,
        "the digest of another call changed nothing"
    );

    let done = case.commit_with(&digest);
    assert_eq!(
        done.status.code(),
        Some(0),
        "the same arguments and the same inputs commit: {}",
        text(&done)
    );
    assert_eq!(json_of(&done)["data"]["committed"], true);
}

/// atip.planjcs.05: a file or record the plan read, changed after the preview, makes the commit PLAN_STALE.
#[test]
fn atip_planjcs_05_a_change_to_what_the_plan_read_is_plan_stale_though_its_effects_are_the_same() {
    for case in cases().into_iter().filter(|case| case.change.is_some()) {
        let preview = case.preview();
        let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
        (case.change.as_ref().unwrap())();
        let after = case.preview();
        assert_eq!(
            after["data"]["effects"], preview["data"]["effects"],
            "{}: the effects are what they were",
            case.leaf
        );
        assert_ne!(
            after["data"]["planDigest"], preview["data"]["planDigest"],
            "{}: what the plan read is in its digest",
            case.leaf
        );
        let before = tree(&case.root);
        let out = case.commit_with(&digest);
        assert_eq!(out.status.code(), Some(2), "{}: {}", case.leaf, text(&out));
        assert_eq!(
            json_of(&out)["error"]["code"],
            "PLAN_STALE",
            "{}",
            case.leaf
        );
        assert_eq!(
            tree(&case.root),
            before,
            "{}: nothing was written",
            case.leaf
        );
        assert!(
            next_argv(&json_of(&out))
                .iter()
                .all(|word| word != "--commit"),
            "{}: meta.next[0] is the preview",
            case.leaf
        );
    }
}

fn lock_file(root: &Path) -> PathBuf {
    root.join(LOCK)
}

/// Waits until `child` holds the repository write lock: the lock file is there and another process cannot take it. A child that
/// ends first never held it, and the test fails (a commit that does not take the lock is the failure this proves).
fn wait_until_held(root: &Path, child: &mut Child) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if lock_file(root).exists() && FileLock::acquire(&lock_file(root), Duration::ZERO).is_err()
        {
            return;
        }
        if let Some(status) = child.try_wait().unwrap() {
            panic!("the run ended ({status}) without the repository write lock ever being held");
        }
        assert!(Instant::now() < deadline, "nobody took the lock");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// How `child` ended, if it did within a second. A commit lets go of the lock before its process ends, so a writer that waited
/// for it may be answered first; a commit nobody waited for still has most of its pause of three seconds before it.
fn ended_by_now(child: &mut Child) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let ended = child.try_wait().unwrap();
        if ended.is_some() || Instant::now() >= deadline {
            return ended;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn spawn(root: &Path, args: &[String], env: &[(&str, &str)]) -> Child {
    let mut command = hermetic::canon();
    command
        .args(args)
        .current_dir(root)
        .env_remove("CANON_ROLE")
        .env_remove("CANON_TEST_REPO_LOCK_WAIT_MS")
        .env_remove("CANON_TEST_HOLD_AFTER_RUN_MS")
        .env("CANON_ACTOR", "canon")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in env {
        command.env(key, value);
    }
    command.spawn().expect("spawn canon")
}

/// A repo set up by `canon init` and a commit it can make: a purge of a kind that has no record.
fn lock_repo() -> (tempfile::TempDir, Vec<String>, String) {
    let dir = tempfile::tempdir().unwrap();
    init_repo(dir.path(), true);
    let args = words(&["purge", "--kind", "run", "--before", "2020-01-01"]);
    let mut preview = args.clone();
    preview.push("--json".to_string());
    let body = json_of(&canon_in(dir.path(), &preview, &[]));
    let digest = body["data"]["planDigest"].as_str().unwrap().to_string();
    (dir, args, digest)
}

fn commit_args(args: &[String], digest: &str) -> Vec<String> {
    let mut all = args.to_vec();
    all.extend([
        "--commit".to_string(),
        format!("--plan-digest={digest}"),
        "--json".to_string(),
    ]);
    all
}

/// atip.planjcs.06: a commit holds the lock for its whole run; another writer waits and writes after it; a preview does not wait.
#[test]
fn atip_planjcs_06_a_writer_waits_for_a_commit_and_a_preview_does_not() {
    let (dir, args, digest) = lock_repo();
    let root = dir.path();
    // The test holds the lock itself while the preview runs: a preview that waited for it could not succeed.
    let held = FileLock::acquire(&lock_file(root), Duration::ZERO).unwrap();
    let mut preview = args.clone();
    preview.push("--json".to_string());
    let seen = canon_in(root, &preview, &[]);
    assert_eq!(seen.status.code(), Some(0), "{}", text(&seen));
    drop(held);

    // The commit keeps the lock for 3s after its last effect (a seam of the debug build), as a long commit would.
    let mut commit = spawn(
        root,
        &commit_args(&args, &digest),
        &[("CANON_TEST_HOLD_AFTER_RUN_MS", "3000")],
    );
    wait_until_held(root, &mut commit);
    let writer = canon_in(
        root,
        &words(&[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo", "--json",
        ]),
        &[],
    );
    assert_eq!(writer.status.code(), Some(0), "{}", text(&writer));
    let ended = ended_by_now(&mut commit);
    assert!(
        ended.is_some_and(|status| status.success()),
        "the writer waited for the commit: the commit ended as the writer did"
    );
    assert!(
        root.join(".canon/ledger/kind=subject").is_dir(),
        "and the writer wrote after it"
    );
}

/// atip.planjcs.07: a commit whose wait runs out starts nothing; a killed holder releases the lock and the file stays.
#[test]
fn atip_planjcs_07_a_wait_that_runs_out_refuses_and_a_killed_holder_releases_the_lock() {
    let (dir, args, digest) = lock_repo();
    let root = dir.path();
    let held = FileLock::acquire(&lock_file(root), Duration::ZERO).unwrap();
    let before = tree(root);
    let out = canon_in(
        root,
        &commit_args(&args, &digest),
        &[(
            "CANON_TEST_REPO_LOCK_WAIT_MS".to_string(),
            "300".to_string(),
        )],
    );
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let body = json_of(&out);
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["retryable"].as_bool()
        ),
        (Some("REPO_LOCK_UNAVAILABLE"), Some(true)),
        "{body}"
    );
    assert_eq!(
        tree(root),
        before,
        "a commit that waited in vain started nothing"
    );
    drop(held);

    // A holder that dies without releasing: the next commit proceeds, and the lock file is still there.
    let mut holder = spawn(
        root,
        &commit_args(&args, &digest),
        &[("CANON_TEST_HOLD_AFTER_RUN_MS", "120000")],
    );
    wait_until_held(root, &mut holder);
    holder.kill().unwrap();
    holder.wait().unwrap();
    assert!(lock_file(root).is_file(), "the lock file is never deleted");
    let again = canon_in(
        root,
        &commit_args(&args, &digest),
        &[(
            "CANON_TEST_REPO_LOCK_WAIT_MS".to_string(),
            "20000".to_string(),
        )],
    );
    assert_eq!(again.status.code(), Some(0), "{}", text(&again));
    assert_eq!(json_of(&again)["data"]["committed"], true);
}

/// atip.planjcs.08: the readers, the dry runs and the previews do not take the lock; a writer does and waits.
#[test]
fn atip_planjcs_08_only_a_run_that_writes_takes_the_lock() {
    // Every leaf of `canon schema` that writes has a row of the policy with its reason; a leaf without one is listed here.
    assert_eq!(
        canon_cli::write_lock::unjudged(),
        Vec::<&str>::new(),
        "a leaf that writes must be judged in `write_lock::POLICY`"
    );
    assert!(
        canon_cli::write_lock::POLICY
            .iter()
            .all(|(path, _, reason)| !path.is_empty() && !reason.is_empty()),
        "every row has its reason"
    );
    let (dir, args, _) = lock_repo();
    let root = dir.path();
    let held = FileLock::acquire(&lock_file(root), Duration::ZERO).unwrap();
    let short = [(
        "CANON_TEST_REPO_LOCK_WAIT_MS".to_string(),
        "200".to_string(),
    )];
    let mut preview = args;
    preview.push("--json".to_string());
    for (what, call) in [
        ("a read", words(&["status", "--json"])),
        ("a preview", preview),
        (
            "a dry run",
            words(&["inventory", "sync", "--dry-run", "--json"]),
        ),
        ("init --check", words(&["init-check", "--json"])),
    ] {
        let out = canon_in(root, &call, &short);
        assert_ne!(
            json_of(&out)["error"]["code"],
            "REPO_LOCK_UNAVAILABLE",
            "{what} does not wait for the lock: {}",
            text(&out)
        );
    }
    let writer = canon_in(
        root,
        &words(&[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo", "--json",
        ]),
        &short,
    );
    assert_eq!(
        json_of(&writer)["error"]["code"],
        "REPO_LOCK_UNAVAILABLE",
        "a writer waits for the lock: {}",
        text(&writer)
    );
    assert_eq!(writer.status.code(), Some(2));
    assert!(
        !root.join(".canon/ledger/kind=subject").exists(),
        "and wrote nothing"
    );
    drop(held);

    // A run that polls holds the lock for each pass, not for the polling: a writer is not blocked by a watcher that is running.
    let mut watcher = spawn(
        root,
        &words(&[
            "ingest-records",
            "--watch",
            "--interval-secs",
            "1",
            "--json",
        ]),
        &[],
    );
    std::thread::sleep(Duration::from_millis(2500));
    assert!(
        watcher.try_wait().unwrap().is_none(),
        "the watcher is still polling"
    );
    let writer = canon_in(
        root,
        &words(&[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo", "--json",
        ]),
        &[],
    );
    let still_polling = watcher.try_wait().unwrap().is_none();
    watcher.kill().unwrap();
    watcher.wait().unwrap();
    assert_eq!(
        writer.status.code(),
        Some(0),
        "a watcher does not hold the lock between its passes: {}",
        text(&writer)
    );
    assert!(
        still_polling,
        "and the writer was served while the watcher polled"
    );
}

fn audit_lines(root: &Path) -> Vec<Value> {
    std::fs::read_to_string(root.join(".canon/audit/access.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// A commit that pauses between the check of its digest and its first effect, with another writer let in at the start of that
/// span: whether the writer is served before the commit ends tells whether the lock covers the span. Returns the commit's exit
/// status and whether it had ended when the writer was answered.
fn writer_during_the_span(
    root: &Path,
    args: &[String],
    digest: &str,
) -> (std::process::ExitStatus, bool, Output) {
    let mut commit = spawn(
        root,
        &commit_args(args, digest),
        &[("CANON_TEST_PAUSE_AFTER_GATE_MS", "3000")],
    );
    wait_until_held(root, &mut commit);
    let writer = canon_in(
        root,
        &words(&[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo", "--json",
        ]),
        &[],
    );
    let ended = ended_by_now(&mut commit);
    let status = ended.unwrap_or_else(|| commit.wait().unwrap());
    (status, ended.is_some(), writer)
}

/// atip.planjcs.14: the lock covers the span from the check of the digest to the first effect: a writer that arrives while a
/// commit sits between them waits for it.
#[test]
fn atip_planjcs_14_the_lock_covers_the_span_between_the_check_and_the_first_effect() {
    let (dir, args, digest) = lock_repo();
    let root = dir.path();
    let (status, ended, writer) = writer_during_the_span(root, &args, &digest);
    assert!(status.success(), "the commit committed");
    assert_eq!(writer.status.code(), Some(0), "{}", text(&writer));
    assert!(
        ended,
        "the writer was served only after the commit had ended: it did not enter the span between the check and the effects"
    );
    assert!(
        root.join(".canon/ledger/kind=subject").is_dir(),
        "and then wrote"
    );
}

/// atip.planjcs.15: a repository with no lock file (set up by 0.34, or never initialised by this canon) is locked from its first
/// call: the file is made, kept out of git without a tracked file edited, and a writer waits.
#[test]
fn atip_planjcs_15_a_repository_without_the_lock_file_is_locked_from_its_first_call() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    init_repo(root, true);
    // A 0.34 repository: no lock file, no line for it in .gitignore.
    let _ = std::fs::remove_file(root.join(LOCK));
    let ignore = std::fs::read_to_string(root.join(".gitignore")).unwrap();
    let ignore: String = ignore
        .lines()
        .filter(|line| !line.contains("repo-write.lock"))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(root.join(".gitignore"), &ignore).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "a 0.34 repository"]);
    let args = words(&["purge", "--kind", "run", "--before", "2020-01-01"]);
    let mut preview = args.clone();
    preview.push("--json".to_string());
    let digest = json_of(&canon_in(root, &preview, &[]))["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        !root.join(LOCK).exists(),
        "a preview takes no lock and makes no file"
    );

    let (status, ended, writer) = writer_during_the_span(root, &args, &digest);
    assert!(status.success());
    assert_eq!(writer.status.code(), Some(0), "{}", text(&writer));
    assert!(
        ended,
        "the first commit of a repository with no lock file held the lock: the writer waited for it"
    );
    assert!(
        root.join(LOCK).is_file(),
        "the first call made the lock file"
    );
    let status = Command::new("git")
        .args(["status", "--porcelain", "--", ".canon/repo-write.lock"])
        .current_dir(root)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&status.stdout),
        "",
        "and kept it out of git status"
    );
    assert!(
        std::fs::read_to_string(root.join(".git/info/exclude"))
            .unwrap()
            .contains("/.canon/repo-write.lock"),
        "by the exclude file of the checkout"
    );
    assert_eq!(
        std::fs::read_to_string(root.join(".gitignore")).unwrap(),
        ignore,
        "without editing a tracked file"
    );
}

/// Every file and directory under `root`, `.git` included: path to bytes (`None` for a directory).
fn whole_tree(root: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if path.is_dir() {
                out.insert(relative, None);
                stack.push(path);
            } else {
                out.insert(relative, Some(std::fs::read(&path).unwrap()));
            }
        }
    }
    out
}

/// A git repository set up the way 0.34 did: no lock file and no line for it in `.gitignore`.
fn repo_of_0_34() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    init_repo(root, true);
    std::fs::remove_file(root.join(LOCK)).unwrap();
    let ignore = std::fs::read_to_string(root.join(".gitignore")).unwrap();
    let ignore: String = ignore
        .lines()
        .filter(|line| !line.contains("repo-write.lock"))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(root.join(".gitignore"), ignore).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "a 0.34 repository"]);
    dir
}

/// atip.planjcs.02 and .10, spec 8.2: a refused commit in a repository that has no lock file makes no file and edits none: the
/// tree, `.git/info/exclude` and the rest of `.git` included, is byte for byte what it was.
#[test]
fn atip_planjcs_10_a_refused_commit_without_the_lock_file_leaves_the_tree_byte_identical() {
    let stale = words(&[
        "purge",
        "--kind",
        "run",
        "--before",
        "2020-01-01",
        "--commit",
        "--plan-digest=sha256:00",
        "--json",
    ]);
    // The exclude file as the checkout has it, with no final line break, and with the directory `.canon` gone.
    for (what, exclude, canon_dir) in [
        ("an exclude file with a final line break", None, true),
        ("an exclude file without one", Some("# local\n*.swp"), true),
        ("no exclude file", Some(""), true),
        ("no .canon directory", None, false),
    ] {
        let dir = repo_of_0_34();
        let root = dir.path();
        match exclude {
            Some("") => std::fs::remove_file(root.join(".git/info/exclude")).unwrap(),
            Some(text) => std::fs::write(root.join(".git/info/exclude"), text).unwrap(),
            None => {}
        }
        if !canon_dir {
            std::fs::remove_dir_all(root.join(".canon")).unwrap();
        }
        let before = whole_tree(root);
        assert!(
            !root.join(LOCK).exists(),
            "{what}: the repository has no lock file"
        );
        let out = canon_in(root, &stale, &[]);
        assert_eq!(out.status.code(), Some(2), "{what}: {}", text(&out));
        assert_eq!(
            json_of(&out)["error"]["code"],
            "PLAN_STALE",
            "{what}: {}",
            text(&out)
        );
        let after = whole_tree(root);
        let differing: Vec<&String> = before
            .keys()
            .chain(after.keys())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|path| before.get(*path) != after.get(*path))
            .collect();
        assert_eq!(
            differing,
            Vec::<&String>::new(),
            "{what}: the refused commit made no file and changed none"
        );
        assert!(!root.join(LOCK).exists(), "{what}: no lock file");
        assert!(
            !std::fs::read_to_string(root.join(".git/info/exclude"))
                .unwrap_or_default()
                .contains("repo-write.lock"),
            "{what}: no exclude line"
        );
    }
}

/// atip.planjcs.09: the purge preview lists its audit line, the commit writes that file and that line; nothing to delete, neither. Run records, the kind the retired session records became.
#[test]
fn atip_planjcs_09_the_purge_preview_lists_the_audit_line_the_commit_writes() {
    let case = purge_runs_case();
    let preview = case.preview();
    let effects = preview["data"]["effects"].as_array().unwrap();
    assert_eq!(
        effects.len(),
        3,
        "two deletes and the audit line: {preview}"
    );
    let audit = effects.last().unwrap();
    assert_eq!(audit["action"], "append", "{preview}");
    assert_eq!(audit["path"], ".canon/audit/access.jsonl", "{preview}");
    assert_eq!(audit["line"]["operation"], "purge", "{preview}");
    assert!(
        effects[..2]
            .iter()
            .all(|effect| effect["action"] == "delete"),
        "{preview}"
    );
    assert!(
        audit_lines(&case.root).is_empty(),
        "the preview wrote no audit line"
    );

    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
    let done = case.commit_with(&digest);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    let lines = audit_lines(&case.root);
    assert_eq!(lines.len(), 1, "one audit line: {lines:?}");
    let line = &lines[0];
    assert!(case.root.join(audit["path"].as_str().unwrap()).is_file());
    for key in ["operation", "kind", "scope", "sensitive", "result_counts"] {
        assert_eq!(
            line[key], audit["line"][key],
            "{key}: the line written is the line the effect lists: {line} / {audit}"
        );
    }
    assert_eq!(line["result_counts"], json!({"matched": 2, "deleted": 2}));

    // Nothing before the cutoff: no audit effect, and the commit writes no line.
    let empty = purge_runs_case();
    let mut args = empty.args.clone();
    *args.last_mut().unwrap() = "2000-01-01".to_string();
    let run = |extra: &[&str]| {
        let mut all = args.clone();
        all.extend(extra.iter().map(ToString::to_string));
        all.push("--json".to_string());
        canon_in(&empty.root, &all, &empty.env)
    };
    let nothing = json_of(&run(&[]));
    assert_eq!(nothing["data"]["effects"], json!([]), "{nothing}");
    let digest = nothing["data"]["planDigest"].as_str().unwrap().to_string();
    let done = run(&["--commit", &format!("--plan-digest={digest}")]);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    assert!(
        audit_lines(&empty.root).is_empty(),
        "a purge that deleted nothing writes no audit line"
    );
}

/// atip.planjcs.10: a preview and a refused commit write nothing.
#[test]
fn atip_planjcs_10_a_purge_preview_and_a_refused_commit_leave_the_tree_as_it_was() {
    let case = purge_case();
    let before = tree(&case.root);
    let preview = case.preview();
    assert_eq!(
        tree(&case.root),
        before,
        "the preview wrote nothing, the audit line included"
    );
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
    let stale = case.commit_with(&format!("{digest}0"));
    assert_eq!(stale.status.code(), Some(2), "{}", text(&stale));
    assert_eq!(tree(&case.root), before, "the refused commit wrote nothing");
}

/// The digest 0.34 made: the SHA-256 of the JSON of the effects, as hex, with no prefix.
fn digest_034(effects: &Value) -> String {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Effect034 {
        action: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        record: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    }
    let effects: Vec<Effect034> = serde_json::from_value(effects.clone()).unwrap();
    sha256_hex(&serde_json::to_vec(&effects).unwrap())
}

/// atip.planjcs.11: a digest made the 0.34 way is PLAN_STALE.
#[test]
fn atip_planjcs_11_a_digest_of_0_34_is_plan_stale_on_the_six_commands() {
    for case in cases() {
        let preview = case.preview();
        let old = digest_034(&preview["data"]["effects"]);
        assert_eq!(old.len(), 64);
        let before = tree(&case.root);
        let out = case.commit_with(&old);
        assert_eq!(out.status.code(), Some(2), "{}: {}", case.leaf, text(&out));
        let body = json_of(&out);
        assert_eq!(body["error"]["code"], "PLAN_STALE", "{body}");
        assert_eq!(
            tree(&case.root),
            before,
            "{}: nothing was changed",
            case.leaf
        );
    }
}

/// atip.planjcs.13: the report schemas take their preview members from the contract's Effect and raise the minor.
#[test]
fn atip_planjcs_13_the_report_schemas_hold_the_preview_and_their_minor_is_raised() {
    for command in [
        "purge",
        "artifacts.prune",
        "migrate",
        "migrate-revert",
        "ledger.compact",
    ] {
        let args = words(&["schema", command, "--json"]);
        let out = canon_in(Path::new("."), &args, &[]);
        let body = json_of(&out);
        let doc = &body["data"];
        let report = doc["outputs"][0]["schemaVersion"].as_str().unwrap();
        let (major, minor): (u32, u32) = report
            .split_once('.')
            .map(|(major, minor)| (major.parse().unwrap(), minor.parse().unwrap()))
            .unwrap();
        // the minor the preview raised, or a later major (0.51 renamed purge's progress `store` value)
        assert!(
            major >= 2 || (major == 1 && minor >= 1),
            "{command}: {report}"
        );
        let name = doc["outputs"][0]["schemaRef"]
            .as_str()
            .unwrap()
            .rsplit('/')
            .next()
            .unwrap();
        let mut schemas_args = args;
        schemas_args.insert(schemas_args.len() - 1, "--schemas".to_string());
        let schemas = json_of(&canon_in(Path::new("."), &schemas_args, &[]));
        let schemas = &schemas["data"]["schemas"];
        let schema = &schemas[name];
        for member in ["planDigest", "effects", "committed"] {
            assert!(
                schema["properties"].get(member).is_some(),
                "{command} has {member}: {schema}"
            );
        }
        let items = &schema["properties"]["effects"]["items"];
        assert_eq!(items["type"], "object", "{command}");
        let effect = &items["properties"];
        assert!(
            ["action", "path", "record", "detail"]
                .iter()
                .all(|key| effect.get(key).is_some()),
            "{command}: {effect}"
        );
    }
}

/// `canon` run with `args` and `stdin` as its standard input, in `root`.
fn canon_with_stdin(root: &Path, args: &[String], env: &[(String, String)], stdin: &str) -> Output {
    use std::io::Write as _;
    let mut command = hermetic::canon();
    command
        .args(args)
        .current_dir(root)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "canon")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in env {
        command.env(key, value);
    }
    let mut child = command.spawn().expect("spawn canon");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("canon runs")
}

/// atip.planjcs.17: the commit call of a preview is its own words: a call that came by `--input` is written as argv options with no `--input`, a
/// value that starts with a dash stays with its option, the command is the tool and the argv, it is the call on the line plus `--commit` and
/// `--plan-digest`, and each way of giving the call commits that plan with the call the preview names.
#[test]
fn atip_planjcs_17_the_commit_call_of_a_preview_carries_a_document_as_argv_options_and_a_dash_value_with_its_option()
 {
    // One fresh purge for each way of giving the call: its preview, the commit call it names, and that call run as it is.
    for (way, repo_word) in [
        ("line", None),
        ("inline", None),
        ("stdin", None),
        ("dash", Some("--repo=-dash")),
    ] {
        let case = purge_case();
        let cutoff = case.args.last().cloned().expect("the cutoff");
        let parent = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(&case.root, parent.path().join("-dash")).unwrap();
        let (cwd, repo_args): (&Path, Vec<String>) = match repo_word {
            Some(word) => (parent.path(), vec![word.to_string()]),
            None => (case.root.as_path(), Vec::new()),
        };
        let document = json!({ "kind": "trajectory", "before": cutoff }).to_string();
        let preview_args = |extra: &[&str]| -> Vec<String> {
            let mut args = case.args.clone();
            args.extend(repo_args.iter().cloned());
            args.extend(extra.iter().map(ToString::to_string));
            args.push("--json".to_string());
            args
        };
        // The call on the line is the reference: the arguments as options, then `--commit` and `--plan-digest=<digest>`.
        let reference = json_of(&canon_in(cwd, &preview_args(&[]), &case.env));
        let digest = reference["data"]["planDigest"]
            .as_str()
            .unwrap()
            .to_string();
        let preview = match way {
            "line" => reference.clone(),
            "inline" => json_of(&canon_in(
                cwd,
                &words(&["purge", "--input", &document, "--json"]),
                &case.env,
            )),
            "stdin" => json_of(&canon_with_stdin(
                cwd,
                &words(&["purge", "--input", "-", "--json"]),
                &case.env,
                &document,
            )),
            _ => json_of(&canon_in(cwd, &preview_args(&[]), &case.env)),
        };
        assert_eq!(preview["ok"], true, "{way}: {preview}");
        assert_eq!(
            preview["data"]["planDigest"],
            digest.as_str(),
            "{way}: a call and its document are one plan"
        );
        let commit = next_argv(&preview);
        assert_eq!(
            commit,
            next_argv(&reference),
            "{way}: the same commit call whichever way the call was given"
        );
        let step = &preview["meta"]["next"][0];
        assert_eq!(
            step, &reference["meta"]["next"][0],
            "{way}: the same step whichever way the document came"
        );
        let mut arguments = step["arguments"].clone();
        arguments.as_object_mut().unwrap().remove("repo");
        assert_eq!(step["operation"], "purge", "{way}");
        assert_eq!(
            arguments,
            json!({ "kind": "trajectory", "before": cutoff, "commit": true, "planDigest": digest }),
            "{way}: the call on the line plus commit and planDigest, no input and no document"
        );
        assert!(
            commit.contains(&"--commit".to_string())
                && commit.contains(&format!("--plan-digest={digest}"))
                && commit.last().is_some_and(|word| word == "--json"),
            "{way}: {commit:?}"
        );
        if repo_word.is_some() {
            assert_eq!(
                step["arguments"]["repo"], "-dash",
                "{way}: a value that starts with a dash stays one word"
            );
        }
        // The commit call the preview names, run as it is, commits that plan and makes its effects.
        let before = tree(&case.root);
        let done = canon_in(cwd, &commit, &case.env);
        assert_eq!(done.status.code(), Some(0), "{way}: {}", text(&done));
        let body = json_of(&done);
        assert_eq!(
            (
                body["data"]["committed"].clone(),
                body["data"]["planDigest"].clone()
            ),
            (Value::Bool(true), Value::from(digest.as_str())),
            "{way}: {body}"
        );
        assert_ne!(
            tree(&case.root),
            before,
            "{way}: the commit made its effects"
        );
        // And the call on the line with `--commit --plan-digest` is that same call: on a repository in the same state it commits too.
        let again = purge_case();
        let again_args = {
            let mut args = again.args.clone();
            args.extend(repo_args.iter().cloned());
            args
        };
        let again_cwd: &Path = if repo_word.is_some() {
            std::os::unix::fs::symlink(&again.root, parent.path().join("-dash-again")).unwrap();
            parent.path()
        } else {
            again.root.as_path()
        };
        let mut preview_again = again_args;
        if repo_word.is_some() {
            *preview_again.last_mut().unwrap() = "--repo=-dash-again".to_string();
        }
        preview_again.push("--json".to_string());
        let digest_again =
            json_of(&canon_in(again_cwd, &preview_again, &again.env))["data"]["planDigest"]
                .as_str()
                .unwrap()
                .to_string();
        let mut commit_again = preview_again.clone();
        commit_again.pop();
        commit_again.extend([
            "--commit".to_string(),
            format!("--plan-digest={digest_again}"),
            "--json".to_string(),
        ]);
        let done = canon_in(again_cwd, &commit_again, &again.env);
        assert_eq!(
            done.status.code(),
            Some(0),
            "{way}: the call on the line plus --commit --plan-digest commits: {}",
            text(&done)
        );
        assert_eq!(json_of(&done)["data"]["committed"], true, "{way}");
    }
}

/// atip.planjcs.18: `--commit` without `--plan-digest` and `--plan-digest` without `--commit` are refused on each of the destructive commands, naming the option that
/// is missing, and write nothing; both with the digest of the plan commits, and neither previews.
#[test]
fn atip_planjcs_18_a_commit_without_a_digest_and_a_digest_without_a_commit_are_refused_naming_the_missing_option()
 {
    for case in cases() {
        let digest = case.preview()["data"]["planDigest"]
            .as_str()
            .unwrap()
            .to_string();
        let before = tree(&case.root);
        for (what, extra, missing) in [
            (
                "--commit alone",
                vec!["--commit".to_string()],
                "/planDigest",
            ),
            (
                "--plan-digest alone",
                vec![format!("--plan-digest={digest}")],
                "/commit",
            ),
        ] {
            let words: Vec<&str> = extra.iter().map(String::as_str).collect();
            let out = case.run(&words);
            assert_eq!(
                out.status.code(),
                Some(2),
                "{} {what}: {}",
                case.leaf,
                text(&out)
            );
            let body = json_of(&out);
            assert_eq!(
                (
                    body["error"]["code"].as_str(),
                    body["error"]["field"].as_str()
                ),
                (Some("INPUT_INVALID"), Some(missing)),
                "{} {what}: {body}",
                case.leaf
            );
            assert!(
                body.get("data").is_none(),
                "{} {what}: a refusal has no data",
                case.leaf
            );
            assert_eq!(
                tree(&case.root),
                before,
                "{} {what}: nothing was written",
                case.leaf
            );
        }
        // Neither is a preview, and the digest of the plan with the commit is the only way through.
        assert_eq!(
            case.preview()["data"]["committed"],
            false,
            "{}: neither is a preview",
            case.leaf
        );
        assert_eq!(
            tree(&case.root),
            before,
            "{}: a preview writes nothing",
            case.leaf
        );
        let done = case.commit_with(&digest);
        assert_eq!(
            done.status.code(),
            Some(0),
            "{}: both, with the plan's digest, commit: {}",
            case.leaf,
            text(&done)
        );
        assert_eq!(json_of(&done)["data"]["committed"], true, "{}", case.leaf);
    }
}

/// `args` (a command and its options) with the options in the reverse order: each `--name value` apart or as `--name=value`.
fn options_reversed(args: &[String], joined: bool) -> Vec<String> {
    let at = args
        .iter()
        .position(|word| word.starts_with("--"))
        .unwrap_or(args.len());
    let mut groups: Vec<Vec<String>> = Vec::new();
    for word in &args[at..] {
        match groups.last_mut() {
            Some(group) if !word.starts_with("--") && group.len() == 1 => group.push(word.clone()),
            _ => groups.push(vec![word.clone()]),
        }
    }
    let mut out = args[..at].to_vec();
    for group in groups.into_iter().rev() {
        match (joined, group.as_slice()) {
            (true, [name, value]) => out.push(format!("{name}={value}")),
            _ => out.extend(group),
        }
    }
    out
}

/// atip.planjcs.19: the digest of a preview covers every input of the plan, and only the order and the spelling of the options leave it alone: the
/// call written another way is the same plan and commits with the digest, a changed value or a changed state the plan read is `PLAN_STALE`, and
/// nothing is written by the refusal.
#[test]
fn atip_planjcs_19_a_digest_covers_every_input_and_only_the_order_and_spelling_of_the_options_leave_it_alone()
 {
    // The same call in another order or spelling is the same plan: one digest, and that digest commits it.
    for case in cases() {
        let digest = case.preview()["data"]["planDigest"]
            .as_str()
            .unwrap()
            .to_string();
        let variants = [
            ("options reversed", options_reversed(&case.args, false)),
            ("--name=value", options_reversed(&case.args, true)),
        ];
        for (what, args) in &variants {
            let mut call = args.clone();
            call.push("--json".to_string());
            let out = canon_in(&case.root, &call, &case.env);
            assert_eq!(
                out.status.code(),
                Some(0),
                "{} {what}: {}",
                case.leaf,
                text(&out)
            );
            assert_eq!(
                json_of(&out)["data"]["planDigest"],
                digest.as_str(),
                "{} {what}: the same plan, the same digest",
                case.leaf
            );
        }
        let mut commit = variants[1].1.clone();
        commit.extend([
            "--commit".to_string(),
            format!("--plan-digest={digest}"),
            "--json".to_string(),
        ]);
        let done = canon_in(&case.root, &commit, &case.env);
        assert_eq!(
            done.status.code(),
            Some(0),
            "{}: the digest commits the call written another way: {}",
            case.leaf,
            text(&done)
        );
        assert_eq!(json_of(&done)["data"]["committed"], true, "{}", case.leaf);
    }
    // A changed value is another plan: the digest of the first is `PLAN_STALE` for the second, which writes nothing.
    let case = purge_case();
    let digest = case.preview()["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    let mut other = case.args.clone();
    *other.last_mut().unwrap() = (Utc::now() - chrono::Duration::days(2)).to_rfc3339();
    let mut other_commit = other.clone();
    other_commit.extend([
        "--commit".to_string(),
        format!("--plan-digest={digest}"),
        "--json".to_string(),
    ]);
    let before = tree(&case.root);
    let out = canon_in(&case.root, &other_commit, &case.env);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(json_of(&out)["error"]["code"], "PLAN_STALE");
    assert_eq!(tree(&case.root), before, "a changed value writes nothing");
    // A changed state the plan read is another plan on every command that has such a state, though the effects are the same.
    let mut changed = 0;
    for case in cases().into_iter().filter(|case| case.change.is_some()) {
        let digest = case.preview()["data"]["planDigest"]
            .as_str()
            .unwrap()
            .to_string();
        (case.change.as_ref().unwrap())();
        let before = tree(&case.root);
        let out = case.commit_with(&digest);
        assert_eq!(out.status.code(), Some(2), "{}: {}", case.leaf, text(&out));
        assert_eq!(
            json_of(&out)["error"]["code"],
            "PLAN_STALE",
            "{}",
            case.leaf
        );
        assert_eq!(
            tree(&case.root),
            before,
            "{}: a changed state writes nothing",
            case.leaf
        );
        changed += 1;
    }
    assert!(changed >= 4, "the commands that read state: {changed}");
}
