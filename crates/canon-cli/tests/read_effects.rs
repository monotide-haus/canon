//! `effect: read` in `canon schema` is a promise (#110): a command declared
//! `read` leaves the repository tree as it found it. Agents and sandboxes rely
//! on it, so this test runs every `read` leaf in a scratch repo with a
//! populated `.canon` (subject, change, scenario, evidence, review, finding)
//! and a scenario index that is out of date, then compares the whole tree
//! (every file's content, ignored files included, `.git` excluded) and
//! `git status --porcelain` before and after.
//!
//! The only writes a leaf may make are the paths its `effectNote` names, and
//! only when they are a cache the user never commits.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

/// What a `read` leaf may write, which its `effectNote` must name. A path here
/// is gitignored by `canon init`; the test checks that too.
/// Read leaves whose effectNote declares they refresh stale scenario-index
/// records first: committed ledger/archive records, so they are not in
/// `ALLOWED_WRITES` (whose paths are gitignored) but may change those trees.
const INDEX_REFRESH_LEAVES: &[&str] = &["subjects get"];

const ALLOWED_WRITES: &[(&str, &[&str])] = &[
    ("query", &[".canon/audit/access.jsonl"]),
    // The derived search index and its ignore file (0.31 `canon-0-31-search`): `canon init` ignores the directory.
    (
        "search",
        &[".canon/index/search.db", ".canon/index/.gitignore"],
    ),
    (
        "trace",
        &[".canon/index/search.db", ".canon/index/.gitignore"],
    ),
    // What a read of one change keeps: what each record file says about others, and the code trees it computed (#374).
    (
        "changes get",
        &[
            ".canon/index/records.json",
            ".canon/index/code.json",
            ".canon/index/code.git-index",
            ".canon/index/.gitignore",
        ],
    ),
    // The code trees a list of changes computed (#374).
    (
        "changes list",
        &[
            ".canon/index/code.json",
            ".canon/index/code.git-index",
            ".canon/index/.gitignore",
        ],
    ),
    (
        "briefs list",
        &[
            ".canon/index/code.json",
            ".canon/index/code.git-index",
            ".canon/index/.gitignore",
        ],
    ),
    // The code trees `status` and the gate check keep (#374).
    (
        "status",
        &[
            ".canon/index/code.json",
            ".canon/index/code.git-index",
            ".canon/index/.gitignore",
        ],
    ),
    (
        "gate check",
        &[
            ".canon/index/code.json",
            ".canon/index/code.git-index",
            ".canon/index/.gitignore",
        ],
    ),
    // That a session which holds a work called, and that one which lost it was told: neither is known without the note.
    ("works get", &[".canon/works.db"]),
    ("works list", &[".canon/works.db"]),
    ("works search", &[".canon/works.db"]),
    // Scratch directories in the system temp dir, removed on exit: nothing under the repo.
    ("selftest", &[]),
    ("report check", &[]),
    // A brief is judged on its change's records, found through the index (#374). The digest `--body` shows goes in the git
    // directory.
    (
        "briefs get",
        &[".canon/index/records.json", ".canon/index/.gitignore"],
    ),
    (
        "briefs check",
        &[".canon/index/records.json", ".canon/index/.gitignore"],
    ),
    // A change's workflow standing is read off its records, found through the index (#374).
    (
        "workflows status",
        &[".canon/index/records.json", ".canon/index/.gitignore"],
    ),
];

/// Invocations beyond each leaf's schema example that reach a different read
/// path: `--json` renderings, other record kinds, the routes that used to
/// refresh the scenario index, open the progress store or seed the report's roots.
/// The first word is the leaf the invocation belongs to.
const EXTRA_INVOCATIONS: &[&str] = &[
    "status --json",
    "status --fields subjects --json",
    "gate check --json",
    "gate check --release",
    "runs diff --json",
    "query --kind scenario --json",
    "query --kind evidence --json",
    "query --kind task",
    "query --kind run",
    "query --kind change --history",
    "findings list --change add-login --json",
    "divergences list --json",
    "format .canon/specs --json",
    "briefs check --json",
    "policy get --json",
    "context --json",
    "report check --json",
    "retrieve --for-role reviewer --domain dev --json",
    "search Naming --json",
    "search Si --expand 2",
    "search Naming --node-kind finding --node-kind scenario --top 1",
    "trace add-login_1_1 --json",
];

fn canon(dir: &Path, home: &Path, args: &[String]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env("CANON_ACTOR", "read-effects")
        .env("HOME", home)
        .env(
            "CANON_SKILLS_SOURCE",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../canon/skills"),
        )
        .output()
        .expect("spawn canon binary")
}

fn ok(dir: &Path, home: &Path, args: &[&str]) {
    let out = canon(
        dir,
        home,
        &args
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>(),
    );
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Background maintenance is off: `git commit` may start `git gc --auto`
/// detached, which deletes files under `.git` while `copy_dir` walks it.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A git repo whose `.canon` holds one of every record the read commands
/// look at, committed, with a scenario added to the specs after the last index
/// sync (so a reader that refreshed the index would write).
fn fixture(home: &Path) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "."]);
    ok(repo, home, &["init", "--no-harness"]);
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
    ok(repo, home, &["inventory", "sync"]);
    git(
        repo,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "base",
        ],
    );
    ok(
        repo,
        home,
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            "auth.login.01",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--verification",
            "faithful",
            "--summary",
            "1 passed",
            "--actor",
            "impl",
            "--session",
            "s1",
            "--role",
            "implementer",
        ],
    );
    ok(
        repo,
        home,
        &[
            "reviews",
            "scenario",
            "auth.login.01",
            "--project",
            "root",
            "--actor",
            "alice",
            "--role",
            "reviewer",
            "--session",
            "s2",
            "--original-spec-ref",
            "docs/prd.md",
        ],
    );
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
    ok(repo, home, &["gate", "promote"]);
    // Specs ahead of the index: no `inventory sync` after this.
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
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "fixture"]);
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

/// Every file and directory under `root` except `.git`: relative path to
/// content (`None` for a directory). Ignored files are included, so a write
/// `git status` cannot see still shows.
fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let rel = path.strip_prefix(root).unwrap().to_path_buf();
            if rel == Path::new(".git") {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                out.insert(rel, None);
                walk(root, &path, out);
            } else {
                out.insert(rel, Some(std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// The paths whose existence or content differs between two trees.
fn changed(
    before: &BTreeMap<PathBuf, Option<Vec<u8>>>,
    after: &BTreeMap<PathBuf, Option<Vec<u8>>>,
) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = before
        .keys()
        .chain(after.keys())
        .filter(|p| before.get(*p) != after.get(*p))
        .cloned()
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

fn words(line: &str) -> Vec<String> {
    let (mut out, mut current, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut current));
                    any = false;
                }
            }
            c => {
                current.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(current);
    }
    out
}

/// Runs `args` on a fresh copy of the fixture and returns what it changed.
fn run_on_copy(
    base: &Path,
    home: &Path,
    args: &[String],
) -> (Vec<PathBuf>, String, String, Output) {
    let scratch = TempDir::new().unwrap();
    let repo = scratch.path().join("repo");
    copy_dir(base, &repo);
    let (tree_before, status_before) = (tree(&repo), git(&repo, &["status", "--porcelain"]));
    let out = canon(&repo, home, args);
    let (tree_after, status_after) = (tree(&repo), git(&repo, &["status", "--porcelain"]));
    (
        changed(&tree_before, &tree_after),
        status_before,
        status_after,
        out,
    )
}

#[test]
fn every_read_leaf_leaves_the_repo_tree_unchanged_or_declares_its_write() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    let catalog: Value =
        serde_json::from_str(&canon_cli::spec::render()).expect("the generated catalog");
    let leaves: std::collections::BTreeMap<_, _> = canon_cli::spec::operations(&catalog)
        .into_iter()
        .filter(|(_, doc)| doc["effect"] == "read")
        .map(|(id, doc)| (canon_cli::spec::path_of(id), doc))
        .collect();
    assert!(!leaves.is_empty(), "the catalog lists read operations");

    let mut invocations: Vec<(String, Vec<String>)> = Vec::new();
    for (leaf, doc) in &leaves {
        let example = doc["examples"]
            .as_array()
            .and_then(|examples| examples.first())
            .unwrap_or_else(|| panic!("`{leaf}` has no example"));
        let mut argv: Vec<String> = leaf.split(' ').map(str::to_string).collect();
        argv.push(format!("--input={example}"));
        argv.push("--json".to_string());
        invocations.push((leaf.clone(), argv));
    }
    for line in EXTRA_INVOCATIONS {
        let argv = words(line);
        let leaf = leaves
            .keys()
            .filter(|l| line.starts_with(l.as_str()))
            .max_by_key(|l| l.len())
            .unwrap_or_else(|| panic!("`{line}` belongs to no read leaf"))
            .clone();
        invocations.push((leaf, argv));
    }

    // The declared writes: the table, the notes and the gitignore agree.
    let gitignore = std::fs::read_to_string(base.path().join(".gitignore")).unwrap();
    for (leaf, paths) in ALLOWED_WRITES {
        let detail = leaves
            .get(*leaf)
            .unwrap_or_else(|| panic!("`{leaf}` is no read operation"));
        let note = detail["effectNote"]
            .as_str()
            .unwrap_or_else(|| panic!("`{leaf}` may write {paths:?} but has no effectNote"));
        for path in *paths {
            assert!(
                note.contains(path),
                "`{leaf}`'s effectNote must name {path}: {note}"
            );
            let ignored_dir = format!("{}/", Path::new(path).parent().unwrap().display());
            assert!(
                gitignore.contains(path) || gitignore.contains(&ignored_dir),
                "{path} is a write the user never commits, so `canon init` must gitignore it"
            );
        }
    }
    for (leaf, detail) in &leaves {
        if detail["effectNote"].is_string() {
            assert!(ALLOWED_WRITES.iter().any(|(l, _)| l == leaf) || INDEX_REFRESH_LEAVES.contains(&leaf.as_str()), "`{leaf}` declares a read-effect note the test does not know: add it to ALLOWED_WRITES");
        }
    }

    let mut problems = Vec::new();
    for (leaf, argv) in &invocations {
        let mut allowed: Vec<PathBuf> = ALLOWED_WRITES
            .iter()
            .filter(|(l, _)| l == leaf)
            .flat_map(|(_, paths)| paths.iter().map(PathBuf::from))
            .collect();
        let refreshes = INDEX_REFRESH_LEAVES.contains(&leaf.as_str());
        if refreshes {
            allowed.extend([
                PathBuf::from(".canon/ledger"),
                PathBuf::from(".canon/archive"),
            ]);
        }
        let (changed, status_before, status_after, out) =
            run_on_copy(base.path(), home.path(), argv);
        let unexpected: Vec<&PathBuf> = changed
            .iter()
            .filter(|p| {
                !allowed
                    .iter()
                    .any(|a| a == *p || a.starts_with(p) || (refreshes && p.starts_with(a)))
            })
            .collect();
        if !unexpected.is_empty() {
            problems.push(format!(
                "`canon {}` (leaf `{leaf}`) changed {unexpected:?}; stderr: {}",
                argv.join(" "),
                String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .next()
                    .unwrap_or("")
            ));
        }
        if status_before != status_after && allowed.is_empty() && !refreshes {
            problems.push(format!(
                "`canon {}` changed `git status --porcelain`:\n{status_before}\n->\n{status_after}",
                argv.join(" ")
            ));
        }
        if status_before != status_after && !allowed.is_empty() {
            problems.push(format!("`canon {}` changed `git status --porcelain`, so its declared write is not a gitignored cache:\n{status_after}", argv.join(" ")));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// What `args` prints on a copy of the fixture, optionally after `canon inventory sync` brought the index up to date.
fn stdout_on_copy(base: &Path, home: &Path, sync_first: bool, args: &[&str]) -> String {
    let scratch = TempDir::new().unwrap();
    let repo = scratch.path().join("repo");
    copy_dir(base, &repo);
    if sync_first {
        ok(&repo, home, &["inventory", "sync"]);
    }
    let out = canon(
        &repo,
        home,
        &args
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>(),
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn stale_index_status_and_gate_check_grade_a_stale_index_as_a_sync_would_leave_it_without_writing_it(
) {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    for args in [
        &["gate", "check", "--json"][..],
        &["gate", "check"][..],
        &["status", "--json"][..],
        &["status"][..],
    ] {
        let stale = stdout_on_copy(base.path(), home.path(), false, args);
        let synced = stdout_on_copy(base.path(), home.path(), true, args);
        let (changed, _, _, _) = run_on_copy(
            base.path(),
            home.path(),
            &args
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>(),
        );
        assert!(
            changed.is_empty(),
            "{args:?} must not write the index or its archive: {changed:?}"
        );
        // `data.inputs` names the files the run read: the stale index and the synced one are not the same files (0.50).
        let without_inputs = |text: &str| match serde_json::from_str::<serde_json::Value>(text) {
            Ok(mut doc) => {
                if let Some(data) = doc["data"].as_object_mut() {
                    data.remove("inputs");
                }
                doc.to_string()
            }
            Err(_) => text.to_string(),
        };
        assert_eq!(
            without_inputs(&stale),
            without_inputs(&synced),
            "{args:?}: a reader that does not write still answers from the specs as they are"
        );
    }
    let gate = stdout_on_copy(base.path(), home.path(), false, &["gate", "check"]);
    assert!(
        gate.contains("auth.login.02"),
        "the scenario the index lacks is graded: {gate}"
    );
}

#[test]
fn stale_index_a_recording_command_refreshes_it() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    let argv: Vec<String> = ["artifacts", "store"]
        .iter()
        .map(std::string::ToString::to_string)
        .collect();
    let (changed, _, _, out) = run_on_copy(base.path(), home.path(), &argv);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !changed.is_empty(),
        "the stale index is rebuilt by a command that records something"
    );
}

#[test]
fn dispatch_diff_answers_from_an_empty_progress_tier_without_creating_the_file() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    assert!(
        !base.path().join(".canon/progress.db").exists(),
        "the fixture has never written the progress store"
    );
    let argv: Vec<String> = ["runs", "diff", "--json"]
        .iter()
        .map(std::string::ToString::to_string)
        .collect();
    let (changed, _, _, out) = run_on_copy(base.path(), home.path(), &argv);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        changed.is_empty(),
        "no progress.db, no WAL sidecar: {changed:?}"
    );
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["ok"], true, "{doc}");
    let body = doc["data"].clone();
    assert_eq!(body["declared"], 0, "{body}");
    assert_eq!(
        body["notes"].as_array().map(Vec::len),
        Some(0),
        "an absent progress store is an empty one, not a note: {body}"
    );
}

#[test]
fn a_progress_path_that_exists_but_is_not_a_database_is_an_error_never_an_empty_read() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    for (what, make) in [("a directory", true), ("a file that is not sqlite", false)] {
        let scratch = TempDir::new().unwrap();
        let repo = scratch.path().join("repo");
        copy_dir(base.path(), &repo);
        let progress = repo.join(".canon/progress.db");
        if make {
            std::fs::create_dir_all(&progress).unwrap();
        } else {
            std::fs::write(&progress, b"this is not a sqlite database, just bytes").unwrap();
        }
        for args in [
            &["query", "--kind", "task", "--json"][..],
            &["runs", "diff", "--json"][..],
        ] {
            let out = canon(
                &repo,
                home.path(),
                &args
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect::<Vec<_>>(),
            );
            let text = String::from_utf8_lossy(&out.stdout).into_owned()
                + &String::from_utf8_lossy(&out.stderr);
            if args[0] == "query" {
                assert!(
                    !out.status.success(),
                    "{what}: {args:?} must not succeed with an empty result: {text}"
                );
                assert!(
                    text.contains("progress"),
                    "{what}: the failure names the progress store: {text}"
                );
            } else {
                let doc: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
                assert!(
                    doc["data"]["notes"]
                        .as_array()
                        .is_some_and(|notes| !notes.is_empty()),
                    "{what}: dispatch diff names the unreadable side in its notes: {text}"
                );
            }
        }
    }
}
