//! `canon-0-39-staleness-scope` through the real binary: a directory or a glob declared as the surface of evidence goes stale like a
//! file, a surface that matches nothing is said when it is saved, and the cells whose base commit git cannot read are counted by
//! `gate check` and `status` alike (F1-F4 of the brief).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

// ── The binary and git ──

/// `canon <args> --json` in `dir`; `PATH` is replaced by `path` when given.
fn canon_at(dir: &Path, args: &[&str], path: Option<&std::ffi::OsStr>) -> Output {
    canon_with(dir, args, path, &[])
}

fn canon_with(
    dir: &Path,
    args: &[&str],
    path: Option<&std::ffi::OsStr>,
    env: &[(&str, &str)],
) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .arg("--json")
        .current_dir(dir)
        .env("CANON_ACTOR", "canon")
        .envs(env.iter().copied());
    if let Some(path) = path {
        command.env("PATH", path);
    }
    command.output().expect("spawn canon")
}

fn canon(dir: &Path, args: &[&str]) -> Output {
    canon_at(dir, args, None)
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn body(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not one JSON document ({e}): {}", text(out)))
}

fn ok(dir: &Path, args: &[&str]) -> Value {
    let out = canon(dir, args);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {}", text(&out));
    body(&out)
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git must be on PATH");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

fn write(dir: &Path, relative: &str, content: &str) {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn scenario(n: usize) -> String {
    format!("game.run.{n:02}")
}

/// A committed canon project with `scenarios` scenarios (`game.run.01` ...) and the files of `files`, each holding `1`.
fn project(scenarios: usize, files: &[&str]) -> TempDir {
    project_owned(scenarios, 0, files)
}

/// [`project`], where the first `owned` scenarios are of the subject `demo`.
fn project_owned(scenarios: usize, owned: usize, files: &[&str]) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    if owned > 0 {
        ok(
            repo,
            &[
                "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
            ],
        );
    }
    for n in 1..=scenarios {
        let (id, title) = (scenario(n), format!("A run ends {n}"));
        let mut args = vec![
            "scenarios",
            "create",
            "--id",
            &id,
            "--title",
            &title,
            "--case",
            "failure",
        ];
        if n <= owned {
            args.extend(["--subject", "demo"]);
        }
        ok(repo, &args);
    }
    ok(repo, &["inventory", "sync"]);
    for file in files {
        write(repo, file, "1");
    }
    commit_all(repo, "project");
    dir
}

/// `canon evidence add` for scenario `n` with `surface` declared (none for an empty string).
fn add_evidence(repo: &Path, n: usize, surface: &str) -> Output {
    let id = scenario(n);
    let reference = format!("run-{n}");
    let mut args = vec![
        "evidence",
        "add",
        "--scenario",
        &id,
        "--project",
        "root",
        "--class",
        "test-run",
        "--ref",
        &reference,
        "--role",
        "implementer",
    ];
    if !surface.is_empty() {
        args.extend(["--surface-ref", surface]);
    }
    canon(repo, &args)
}

fn add_evidence_ok(repo: &Path, n: usize, surface: &str) {
    let out = add_evidence(repo, n, surface);
    assert_eq!(
        out.status.code(),
        Some(0),
        "evidence add for {surface}: {}",
        text(&out)
    );
}

/// The `stale-evidence` subjects and details of `gate check`, and its exit status.
fn stale(repo: &Path) -> (Option<i32>, Vec<(String, String)>) {
    let out = canon(repo, &["gate", "check"]);
    let document = body(&out);
    let violations = document["data"]["violations"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut stale: Vec<(String, String)> = violations
        .iter()
        .filter(|v| v["class"] == "stale-evidence")
        .map(|v| {
            (
                v["subject"].as_str().unwrap().to_string(),
                v["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    stale.sort();
    (out.status.code(), stale)
}

fn subjects(stale: &[(String, String)]) -> Vec<&str> {
    stale.iter().map(|(subject, _)| subject.as_str()).collect()
}

// ── F1: the match ──

/// gate.staleness-scope.01 (F1): evidence that declares `src/`, `src`, `src/**` and `src/*.rs` is stale once `src/a.rs` is edited and committed, and each reason names the
/// declaration that matched and the path it matched.
#[test]
fn gate_staleness_scope_01_a_directory_and_a_glob_declared_as_the_surface_go_stale_when_a_file_under_them_changes()
 {
    let dir = project(4, &["src/a.rs", "lib/z.rs"]);
    let repo = dir.path();
    let declared = ["src/", "src", "src/**", "src/*.rs"];
    for (i, surface) in declared.iter().enumerate() {
        add_evidence_ok(repo, i + 1, surface);
    }
    commit_all(repo, "evidence");
    let (status, stale_now) = stale(repo);
    assert_eq!(
        (status, stale_now.len()),
        (Some(0), 0),
        "the evidence is current before the edit"
    );

    write(repo, "src/a.rs", "2");
    commit_all(repo, "edit src/a.rs");
    let (status, stale_after) = stale(repo);
    assert_eq!(status, Some(1));
    assert_eq!(
        subjects(&stale_after),
        [scenario(1), scenario(2), scenario(3), scenario(4)],
        "{stale_after:?}"
    );
    for (i, surface) in declared.iter().enumerate() {
        let detail = &stale_after[i].1;
        assert!(
            detail.contains(&format!("`{surface}`")) && detail.contains("`src/a.rs`"),
            "the reason names the declaration and the path: {detail}"
        );
    }
}

/// gate.staleness-scope.02 (F1, failure path): a file below `src/x` does not match `src/*.rs`; the root `Cargo.toml` is not the manifest of a crate; the exact file and `effect:` answer
/// as before.
#[test]
fn gate_staleness_scope_02_a_glob_that_stops_at_a_slash_and_a_name_at_the_root_are_not_stale_for_a_file_further_down()
 {
    let dir = project(
        4,
        &[
            "src/a.rs",
            "src/x/b.rs",
            "Cargo.toml",
            "crates/x/Cargo.toml",
        ],
    );
    let repo = dir.path();
    for (i, surface) in ["src/*.rs", "Cargo.toml", "src/a.rs", "effect:payments"]
        .iter()
        .enumerate()
    {
        add_evidence_ok(repo, i + 1, surface);
    }
    commit_all(repo, "evidence");

    write(repo, "src/x/b.rs", "2");
    write(repo, "crates/x/Cargo.toml", "2");
    commit_all(repo, "edit two files that none of the four covers");
    let (status, stale_now) = stale(repo);
    assert_eq!(
        (status, subjects(&stale_now)),
        (Some(0), Vec::<&str>::new()),
        "{stale_now:?}"
    );

    write(repo, "src/a.rs", "2");
    commit_all(repo, "edit the exact file");
    let (status, stale_after) = stale(repo);
    assert_eq!(status, Some(1));
    assert_eq!(
        subjects(&stale_after),
        [scenario(1), scenario(3)],
        "`src/*.rs` and `src/a.rs` cover src/a.rs; the root manifest and the effect do not: {stale_after:?}"
    );
}

/// gate.staleness-scope.03 (F1): `code.exclude`, the policy's `code_scopes` and a surface ref read a pattern with a `/` the same way. Each row is judged by the code tree (a file
/// that is excluded leaves the tree as it was), by the compiled scope, and by the surface matcher.
#[test]
fn gate_staleness_scope_03_the_three_readers_of_a_pattern_with_a_slash_give_one_answer() {
    use canon_model::path_glob::{Anchor, Glob};
    let table: [(&str, &str, bool); 10] = [
        ("src/**", "src/a.rs", true),
        ("src/*.rs", "src/a.rs", true),
        ("src/*.rs", "src/x/b.rs", false),
        ("src/", "src/a.rs", true),
        ("/src/**", "src/x/b.rs", true),
        ("lib/*/m.rs", "lib/a/m.rs", true),
        ("lib/*/m.rs", "lib/a/b/m.rs", false),
        ("lib/**/m.rs", "lib/a/b/m.rs", true),
        ("a?c/x", "abc/x", true),
        ("a?c/x", "a/c/x", false),
    ];
    for (pattern, path, expected) in table {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q", "-b", "main"]);
        write(
            repo,
            "canon.yaml",
            &format!("code:\n  exclude:\n    - '{pattern}'\n"),
        );
        write(repo, "keep.txt", "1");
        commit_all(repo, "keep");
        let without = canon_cli::git_rev::code_tree(repo, None).unwrap().tree;
        write(repo, path, "1");
        let with = canon_cli::git_rev::code_tree(repo, None).unwrap().tree;
        let by_exclude = with == without;
        let by_scope = canon_cli::code_scopes::compile(&[pattern.to_string()])
            .iter()
            .any(|glob| glob.matches(path));
        let by_surface = Glob::new(pattern, Anchor::Root).matches(path);
        assert_eq!(
            (by_exclude, by_scope, by_surface),
            (expected, expected, expected),
            "`{pattern}` against `{path}`: code.exclude, code_scopes, surface ref"
        );
    }
}

// ── F2: the warning at write time ──

/// gate.staleness-scope.04 (F2): a value that matches no file is saved with `SURFACE_REF_UNMATCHED` naming it, and the exit status is 0; a value that matches, and an effect, say nothing.
#[test]
fn gate_staleness_scope_04_a_surface_that_matches_no_file_is_saved_with_a_warning() {
    let dir = project(3, &["src/a.rs"]);
    let repo = dir.path();
    let out = add_evidence(repo, 1, "src/nope/**");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let warnings = body(&out)["meta"]["warnings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let unmatched: Vec<&Value> = warnings
        .iter()
        .filter(|w| w["code"] == "SURFACE_REF_UNMATCHED")
        .collect();
    assert_eq!(unmatched.len(), 1, "{warnings:?}");
    assert!(
        unmatched[0]["message"]
            .as_str()
            .unwrap()
            .contains("`src/nope/**`"),
        "{unmatched:?}"
    );
    let saved = records::records_below(&repo.join(".canon/ledger/kind=evidence"))
        .iter()
        .any(|record| record.to_string().contains("src/nope/**"));
    assert!(saved, "the value is recorded as given");

    for (n, surface) in [(2, "src/"), (3, "effect:payments")] {
        let out = add_evidence(repo, n, surface);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out));
        let said: Vec<Value> = body(&out)["meta"]["warnings"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            said.iter().all(|w| w["code"] != "SURFACE_REF_UNMATCHED"),
            "`{surface}` matches: {said:?}"
        );
    }
}

/// gate.staleness-scope.05 (F2, failure path): a value outside the repository is refused as before, with `USAGE`, and nothing is saved.
#[test]
fn gate_staleness_scope_05_a_surface_outside_the_repository_is_still_refused_as_usage() {
    let dir = project(1, &["src/a.rs"]);
    let repo = dir.path();
    let out = add_evidence(repo, 1, "../x");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(text(&out).contains("INPUT_INVALID"), "{}", text(&out));
    assert!(records::files_below(&repo.join(".canon/ledger/kind=evidence")).is_empty());
}

// ── F3 and F4: the cells git could not read ──

/// The advisory of `gate check` and the warning of `status`, as the message each says (`None` when it says nothing).
fn said(repo: &Path, path: Option<&std::ffi::OsStr>) -> (Option<String>, Option<String>) {
    said_with(repo, path, &[])
}

fn said_with(
    repo: &Path,
    path: Option<&std::ffi::OsStr>,
    env: &[(&str, &str)],
) -> (Option<String>, Option<String>) {
    let gate = body(&canon_with(repo, &["gate", "check"], path, env));
    let advisory = gate["data"]["advisories"]
        .as_array()
        .and_then(|list| list.iter().find(|a| a["kind"] == "staleness_unresolvable"))
        .map(|a| a["message"].as_str().unwrap().to_string());
    let status = body(&canon_with(repo, &["status"], path, env));
    let warning = status["meta"]["warnings"]
        .as_array()
        .and_then(|list| list.iter().find(|w| w["code"] == "STALENESS_UNRESOLVABLE"))
        .map(|w| w["message"].as_str().unwrap().to_string());
    (advisory, warning)
}

/// Both say one sentence, and it is the same one; the sentence is returned.
fn both_say(repo: &Path, path: Option<&std::ffi::OsStr>) -> String {
    let (advisory, warning) = said(repo, path);
    let advisory =
        advisory.unwrap_or_else(|| panic!("gate check has no staleness_unresolvable advisory"));
    assert_eq!(
        Some(&advisory),
        warning.as_ref(),
        "gate check and status say the same count and reasons"
    );
    advisory
}

/// A project whose one evidence record (surface `src/`) has its base commit on a branch `main` does not contain: the record's ledger was moved
/// to `main` by `git checkout side -- .canon/ledger`.
fn ledger_moved_from_another_branch() -> TempDir {
    let dir = project(1, &["src/main.rs"]);
    let repo = dir.path();
    git(repo, &["checkout", "-q", "-b", "side"]);
    write(repo, "src/main.rs", "2");
    commit_all(repo, "side work");
    add_evidence_ok(repo, 1, "src/");
    commit_all(repo, "side evidence");
    git(repo, &["checkout", "-q", "main"]);
    git(repo, &["checkout", "side", "--", ".canon/ledger"]);
    write(repo, "src/main.rs", "3");
    commit_all(repo, "main takes the ledger");
    dir
}

/// A project with its evidence recorded, then the code changed, over three commits: the base of the record is the first.
fn project_with_a_change_after_its_evidence() -> TempDir {
    let dir = project(1, &["src/main.rs"]);
    let repo = dir.path();
    add_evidence_ok(repo, 1, "src/");
    commit_all(repo, "evidence");
    write(repo, "src/main.rs", "2");
    commit_all(repo, "code moved");
    dir
}

fn clone_of(origin: &Path, shallow: bool) -> TempDir {
    let dir = TempDir::new().unwrap();
    let url = format!("file://{}", origin.display());
    let mut args = vec!["clone", "-q"];
    if shallow {
        args.extend(["--depth", "1"]);
    }
    args.extend([url.as_str(), "."]);
    git(dir.path(), &args);
    dir
}

/// gate.staleness-scope.06 (F3, F4): a shallow clone has no base commit; `gate check` says `base_missing 1`, with the instruction to unshallow, and `status`
/// says the same; the violation list and the exit status are those of a base that adds nothing.
#[test]
fn gate_staleness_scope_06_a_shallow_clone_is_counted_as_base_missing_with_the_unshallow_instruction()
 {
    let origin = project_with_a_change_after_its_evidence();
    let shallow = clone_of(origin.path(), true);
    let message = both_say(shallow.path(), None);
    assert!(
        message.contains("base_missing") && message.contains(&scenario(1)),
        "{message}"
    );
    assert!(message.contains("git fetch --unshallow"), "{message}");
    let (status, stale_shallow) = stale(shallow.path());
    assert_eq!(
        (status, stale_shallow.len()),
        (Some(0), 0),
        "the cell adds nothing, as it did before the count"
    );
}

/// gate.staleness-scope.07 (F3, failure path): in a full clone of the same repository neither says anything, and the evidence is stale there as in the
/// repository itself.
#[test]
fn gate_staleness_scope_07_a_full_clone_has_every_base_and_says_nothing() {
    let origin = project_with_a_change_after_its_evidence();
    let (status, stale_origin) = stale(origin.path());
    assert_eq!(
        (status, stale_origin.len()),
        (Some(1), 1),
        "in the repository itself the evidence is stale"
    );
    let full = clone_of(origin.path(), false);
    assert_eq!(
        said(full.path(), None),
        (None, None),
        "a full clone has every base"
    );
    assert_eq!(
        stale(full.path()),
        (Some(1), stale_origin),
        "and the same violations as the repository"
    );
}

/// gate.staleness-scope.11 (F4): `status` and `gate check` count the same cells for the same reasons: one sentence, said twice, in a shallow clone and with no
/// git on the `PATH`.
#[test]
fn gate_staleness_scope_11_status_and_gate_check_say_the_same_count_and_reasons() {
    let origin = project_with_a_change_after_its_evidence();
    let shallow = clone_of(origin.path(), true);
    let (advisory, warning) = said(shallow.path(), None);
    assert!(
        advisory.is_some() && advisory == warning,
        "{advisory:?} vs {warning:?}"
    );
    let empty = TempDir::new().unwrap();
    let (advisory, warning) = said(origin.path(), Some(empty.path().as_os_str()));
    assert!(
        advisory
            .as_deref()
            .is_some_and(|m| m.contains("git_unavailable 1"))
            && advisory == warning,
        "{advisory:?} vs {warning:?}"
    );
}

/// gate.staleness-scope.08 (F3, F4): a base commit that `git gc --prune=now` removed is `base_missing`, and the clone is not shallow, so there is no instruction to unshallow.
#[test]
fn gate_staleness_scope_08_a_pruned_base_commit_is_counted_as_base_missing() {
    let dir = ledger_moved_from_another_branch();
    let repo = dir.path();
    git(repo, &["branch", "-q", "-D", "side"]);
    git(repo, &["reflog", "expire", "--expire=now", "--all"]);
    git(repo, &["gc", "-q", "--prune=now"]);

    let message = both_say(repo, None);
    assert!(
        message.contains("base_missing") && !message.contains("--unshallow"),
        "{message}"
    );
    let (status, stale_now) = stale(repo);
    assert_eq!(
        (status, stale_now.len()),
        (Some(0), 0),
        "a base that is gone adds nothing"
    );
}

/// gate.staleness-scope.09 (F3, F4): a ledger moved from another branch has a base that is there but is not an ancestor: `base_not_ancestor 1`, and the verdict is judged from
/// `<base>..HEAD` as it was, which is stale here (src/main.rs differs between the two).
#[test]
fn gate_staleness_scope_09_a_ledger_moved_from_another_branch_is_counted_as_base_not_ancestor_and_judged_from_the_range()
 {
    let dir = ledger_moved_from_another_branch();
    let repo = dir.path();
    let message = both_say(repo, None);
    assert!(
        message.contains("base_not_ancestor") && !message.contains("base_missing"),
        "{message}"
    );
    let (status, stale_now) = stale(repo);
    assert_eq!(
        (status, subjects(&stale_now)),
        (Some(1), vec![scenario(1).as_str()]),
        "{stale_now:?}"
    );
}

/// gate.staleness-scope.10 (F3, F4): with no `git` on the `PATH` git cannot answer: `git_unavailable`, and the violations are the ones that need no git.
#[test]
fn gate_staleness_scope_10_no_git_on_the_path_is_counted_as_git_unavailable() {
    let origin = project_with_a_change_after_its_evidence();
    let repo = origin.path();
    let empty = TempDir::new().unwrap();
    let path = empty.path().as_os_str();
    let message = both_say(repo, Some(path));
    assert!(
        message.contains("git_unavailable") && !message.contains("base_missing"),
        "{message}"
    );
}

/// A `git` ahead on the `PATH` that sleeps on `diff ... ..HEAD` and runs the real one otherwise.
fn git_that_sleeps_on_the_range_diff(dir: &Path) -> std::ffi::OsString {
    git_that_sleeps_on(dir, "*\" diff \"*\"..HEAD\"*")
}

/// A `git` ahead on the `PATH` that sleeps when its arguments match the `case` pattern `when`.
fn git_that_sleeps_on(dir: &Path, when: &str) -> std::ffi::OsString {
    let original = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&original)
        .map(|d| d.join("git"))
        .find(|p| p.is_file())
        .expect("git is on the PATH");
    let script = format!(
        "#!/bin/sh\ncase \" $* \" in\n  {when}) sleep 30 ;;\nesac\nexec '{}' \"$@\"\n",
        real.display()
    );
    let wrapper = dir.join("git");
    std::fs::write(&wrapper, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::join_paths(std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&original)))
        .unwrap()
}

/// gate.staleness-scope.10 (F3, F4, failure path): the base probes answer but the `<base>..HEAD` diff runs past its deadline: the cell is `git_unavailable`, said by
/// `gate check` and `status` alike, and no verdict changes (no `stale-evidence`).
#[test]
fn gate_staleness_scope_10_a_range_diff_that_runs_past_its_deadline_is_counted_as_git_unavailable()
{
    let origin = project_with_a_change_after_its_evidence();
    let repo = origin.path();
    let bin = TempDir::new().unwrap();
    let path = git_that_sleeps_on_the_range_diff(bin.path());
    let env = [("CANON_TEST_GIT_DEADLINE_MS", "1000")];
    let (advisory, warning) = said_with(repo, Some(&path), &env);
    assert!(
        advisory
            .as_deref()
            .is_some_and(|m| m.contains("git_unavailable 1"))
            && advisory == warning,
        "{advisory:?} vs {warning:?}"
    );
    let gate = body(&canon_with(repo, &["gate", "check"], Some(&path), &env));
    let stale = gate["data"]["violations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|v| v["class"] == "stale-evidence")
        .count();
    assert_eq!(
        stale, 0,
        "a query with no answer is not a stale verdict: {gate}"
    );
}

/// gate.staleness-scope.10 (F3, F4, failure path): a git that hangs on the question about all base commits at once is
/// stopped at its deadline, and every commit is then asked about singly: `gate check` and `status` answer as they do of
/// a git that does not hang. One that hangs on a single question too leaves every cell `git_unavailable`.
#[test]
fn gate_staleness_scope_10_a_batch_that_runs_past_its_deadline_is_asked_singly() {
    let dir = project(2, &["src/main.rs"]);
    let repo = dir.path();
    add_evidence_ok(repo, 1, "src/");
    commit_all(repo, "evidence");
    write(repo, "src/main.rs", "2");
    commit_all(repo, "code moved");
    add_evidence_ok(repo, 2, "src/");
    commit_all(repo, "more evidence");
    write(repo, "src/main.rs", "3");
    commit_all(repo, "code moved again");

    let env = [("CANON_TEST_GIT_DEADLINE_MS", "1000")];
    let judged = |path: Option<&std::ffi::OsStr>| {
        let gate = body(&canon_with(repo, &["gate", "check"], path, &env));
        (
            gate["data"]["violations"].clone(),
            gate["data"]["advisories"].clone(),
        )
    };
    let healthy = judged(None);
    assert!(
        healthy.0.to_string().contains("stale-evidence"),
        "{healthy:?}"
    );

    let bin = TempDir::new().unwrap();
    let path = git_that_sleeps_on(bin.path(), "*\" cat-file --batch-check \"");
    assert_eq!(judged(Some(&path)), healthy);
    assert_eq!(said_with(repo, Some(&path), &env), (None, None));

    let bin = TempDir::new().unwrap();
    let path = git_that_sleeps_on(
        bin.path(),
        "*\" cat-file --batch-check \"|*\" merge-base \"*",
    );
    let (advisory, warning) = said_with(repo, Some(&path), &env);
    assert!(
        advisory
            .as_deref()
            .is_some_and(|m| m.contains("git_unavailable 2"))
            && advisory == warning,
        "{advisory:?} vs {warning:?}"
    );
}

/// gate.staleness-scope.10 (F3, F4, failure path): one commit changes the declared surface and adds a name no UTF-8 string spells; the diff cannot be read, so the
/// cell is `git_unavailable` in `gate check` and `status`, and not stale.
#[test]
fn gate_staleness_scope_10_a_name_that_is_not_utf8_in_the_range_is_counted_as_git_unavailable() {
    let dir = project(1, &["src/a.rs"]);
    let repo = dir.path();
    add_evidence_ok(repo, 1, "src/a.rs");
    commit_all(repo, "evidence");
    write(repo, "src/a.rs", "2");
    git(repo, &["add", "-A"]);
    let blob = {
        let mut child = Command::new("git")
            .args(["hash-object", "-w", "--stdin"])
            .current_dir(repo)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(child.stdin.as_mut().unwrap(), b"x").unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout)
            .unwrap()
            .trim()
            .to_string()
    };
    let mut entry = format!("100644 {blob}\tsrc/").into_bytes();
    entry.extend_from_slice(b"\xff.rs\n");
    let mut child = Command::new("git")
        .args(["update-index", "--add", "--index-info"])
        .current_dir(repo)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(child.stdin.as_mut().unwrap(), &entry).unwrap();
    assert!(child.wait().unwrap().success());
    git(
        repo,
        &[
            "commit",
            "-q",
            "-m",
            "surface changed and a name that is not UTF-8",
        ],
    );

    let message = both_say(repo, None);
    assert!(message.contains("git_unavailable"), "{message}");
    assert_eq!(stale(repo).1.len(), 0, "no list, no stale verdict");
}

/// gate.staleness-scope.12 (F4, failure path): with nothing unread neither says anything; the two report what the other does or both are silent.
#[test]
fn gate_staleness_scope_12_when_every_base_is_read_neither_gate_check_nor_status_says_anything() {
    let dir = project_with_a_change_after_its_evidence();
    assert_eq!(said(dir.path(), None), (None, None));
    let empty = project(1, &["src/main.rs"]);
    assert_eq!(
        said(empty.path(), None),
        (None, None),
        "no evidence, no cell"
    );
}

// ── canon-0-70-stale-paths: the list of stale evidence ──

/// The text of `canon <args>`, which must exit `status`.
fn printed(repo: &Path, args: &[&str], status: i32) -> String {
    let out = hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env("CANON_ACTOR", "canon")
        .output()
        .expect("spawn canon");
    assert_eq!(out.status.code(), Some(status), "{args:?}: {}", text(&out));
    String::from_utf8(out.stdout).unwrap()
}

/// `data.subjects[].staleEvidence` of the subject `demo` in `canon status`; null when it has none.
fn status_list(repo: &Path) -> Value {
    let status = ok(repo, &["status"]);
    let subjects = status["data"]["subjects"].as_array().unwrap().clone();
    let demo = subjects.into_iter().find(|s| s["id"] == "demo");
    demo.unwrap_or_else(|| panic!("no subject demo: {status}"))["staleEvidence"].clone()
}

/// `data.staleEvidence` of `canon gate check <args>`; null when it has none.
fn gate_list(repo: &Path, args: &[&str]) -> Value {
    let mut all = vec!["gate", "check"];
    all.extend(args);
    body(&canon(repo, &all))["data"]["staleEvidence"].clone()
}

fn head(repo: &Path) -> String {
    git(repo, &["rev-parse", "HEAD"])
}

/// The scenarios `n` of the spec root `root`, as a group of a list names them.
fn listed(numbers: &[usize]) -> Value {
    numbers
        .iter()
        .map(|&n| serde_json::json!({"project": "root", "scenario": scenario(n)}))
        .collect()
}

/// The ids of the scenarios of every group of `list`, each once.
fn ids(list: &Value) -> std::collections::BTreeSet<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .flat_map(|group| group["scenarios"].as_array().unwrap())
        .map(|s| s["scenario"].as_str().unwrap().to_string())
        .collect()
}

/// `evidence-stale` at `level`, with one commit behind allowed.
fn set_policy(repo: &Path, level: &str) {
    policy::put(
        repo,
        format!(
            "lint: {{ rules: {{ evidence-stale: {{ level: {level}, options: {{ max_commits_behind: 1 }} }} }} }}\n"
        ),
    );
}

/// gate.staleness-scope.23: both commands name every changed path under the declared surface, and a text the first three.
#[test]
fn gate_staleness_scope_23_both_commands_list_a_changed_declared_surface_with_its_paths() {
    let files = ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs", "src/e.rs"];
    let dir = project_owned(1, 1, &files);
    let repo = dir.path();
    let base = head(repo);
    add_evidence_ok(repo, 1, "src");
    commit_all(repo, "evidence");
    for file in files {
        write(repo, file, "2");
    }
    commit_all(repo, "edit src");

    let expected = serde_json::json!([{
        "cause": "declared_surface",
        "scenarios": listed(&[1]),
        "commit": base,
        "paths": files,
    }]);
    assert_eq!(status_list(repo), expected);
    assert_eq!(gate_list(repo, &[]), expected);
    let header = "stale evidence: code moved under 1 scenario(s)\n";
    let line = format!(
        "game.run.01 — declared surface, since {}: src/a.rs, src/b.rs, src/c.rs, … 2 more\n",
        &base[..8]
    );
    for (args, status) in [(&["status"][..], 0), (&["gate", "check"][..], 1)] {
        let out = printed(repo, args, status);
        assert!(out.contains(header) && out.contains(&line), "{out}");
        assert!(!out.contains(&base), "the commit is short in text: {out}");
    }
}

/// gate.staleness-scope.24: past `max_commits_behind` both counts and the code paths, without canon's records and
/// `code.exclude`.
#[test]
fn gate_staleness_scope_24_commits_past_the_ceiling_are_listed_with_the_code_paths() {
    let dir = project_owned(1, 1, &["src/a.rs", "src/b.rs"]);
    let repo = dir.path();
    set_policy(repo, "error");
    commit_all(repo, "policy");
    let base = head(repo);
    add_evidence_ok(repo, 1, "");
    // the record of the evidence goes into the first code commit, with a file of `code.exclude`
    write(repo, "src/a.rs", "2");
    write(repo, "docs/notes.md", "notes");
    commit_all(repo, "one");
    write(repo, "src/b.rs", "2");
    commit_all(repo, "two");
    let changed = git(repo, &["diff", "--name-only", &base, "HEAD"]);
    assert!(changed.contains(".canon/ledger/"), "{changed}");

    let expected = serde_json::json!([{
        "cause": "commits_behind",
        "scenarios": listed(&[1]),
        "commit": base,
        "paths": ["src/a.rs", "src/b.rs"],
        "commitsBehind": 2,
        "maxCommitsBehind": 1,
    }]);
    assert_eq!(status_list(repo), expected);
    assert_eq!(gate_list(repo, &[]), expected);
    let line = format!(
        "game.run.01 — 2 commits behind (max 1), since {}: src/a.rs, src/b.rs\n",
        &base[..8]
    );
    for (args, status) in [(&["status"][..], 0), (&["gate", "check"][..], 1)] {
        let out = printed(repo, args, status);
        assert!(out.contains(&line), "{out}");
    }
}

/// gate.staleness-scope.24 in a repository that is a directory of its work tree: git names the paths from the top of that
/// tree, and the records and `code.exclude` are still told from the code.
#[test]
fn gate_staleness_scope_24_a_repository_below_the_top_of_its_work_tree_lists_its_code_alone() {
    let dir = project_owned(1, 1, &["src/a.rs", "src/b.rs"]);
    let top = TempDir::new().unwrap();
    let repo = &top.path().join("app");
    std::fs::rename(dir.path(), repo).unwrap();
    std::fs::rename(repo.join(".git"), top.path().join(".git")).unwrap();
    set_policy(repo, "error");
    commit_all(top.path(), "a directory below the top");
    let base = head(repo);
    add_evidence_ok(repo, 1, "");
    write(repo, "src/a.rs", "2");
    write(repo, "docs/notes.md", "notes");
    commit_all(top.path(), "one");
    write(repo, "src/b.rs", "2");
    commit_all(top.path(), "two");
    let changed = git(repo, &["diff", "--name-only", &base, "HEAD"]);
    assert!(changed.contains("app/.canon/ledger/"), "{changed}");

    for list in [status_list(repo), gate_list(repo, &[])] {
        assert_eq!(list[0]["cause"], "commits_behind", "{list}");
        assert_eq!(
            list[0]["paths"],
            serde_json::json!(["app/src/a.rs", "app/src/b.rs"]),
            "{list}"
        );
    }
}

/// gate.staleness-scope.15: a change outside the surface and evidence of the code as it stands list nothing, and with
/// nothing stale neither answer has a list.
#[test]
fn gate_staleness_scope_15_evidence_the_code_did_not_move_under_is_not_listed() {
    let dir = project_owned(2, 2, &["src/a.rs", "lib/z.rs"]);
    let repo = dir.path();
    add_evidence_ok(repo, 1, "src");
    add_evidence_ok(repo, 2, "lib");
    commit_all(repo, "evidence");
    write(repo, "lib/z.rs", "2");
    commit_all(repo, "outside src");
    add_evidence_ok(repo, 2, "lib");
    commit_all(repo, "evidence again");

    assert_eq!(status_list(repo), Value::Null);
    assert_eq!(gate_list(repo, &[]), Value::Null);
    for args in [&["status"][..], &["gate", "check"][..]] {
        let out = printed(repo, args, 0);
        assert!(!out.contains("stale evidence"), "{out}");
    }

    write(repo, "src/a.rs", "2");
    commit_all(repo, "under src");
    let expected = ids(&serde_json::json!([{ "scenarios": listed(&[1]) }]));
    assert_eq!(ids(&status_list(repo)), expected);
    assert_eq!(ids(&gate_list(repo, &[])), expected);
}

/// gate.staleness-scope.16: `evidence-stale: warn` marks each group, and `off` lists none.
#[test]
fn gate_staleness_scope_16_warn_marks_its_groups_and_off_lists_none() {
    let dir = project_owned(1, 1, &["src/a.rs"]);
    let repo = dir.path();
    set_policy(repo, "warn");
    commit_all(repo, "policy");
    add_evidence_ok(repo, 1, "src");
    commit_all(repo, "evidence");
    write(repo, "src/a.rs", "2");
    commit_all(repo, "edit");

    for list in [status_list(repo), gate_list(repo, &[])] {
        let groups = list.as_array().unwrap_or_else(|| panic!("{list}"));
        let causes: Vec<&str> = groups
            .iter()
            .map(|g| g["cause"].as_str().unwrap())
            .collect();
        assert_eq!(causes, ["declared_surface", "commits_behind"], "{list}");
        assert!(groups.iter().all(|g| g["warnOnly"] == true), "{list}");
    }
    for args in [&["status"][..], &["gate", "check"][..]] {
        let out = printed(repo, args, 0);
        assert_eq!(
            out.matches("src/a.rs (evidence-stale: warn)\n").count(),
            2,
            "{out}"
        );
    }

    set_policy(repo, "off");
    assert_eq!(status_list(repo), Value::Null);
    assert_eq!(gate_list(repo, &[]), Value::Null);
}

/// gate.staleness-scope.17: a scenario of no subject is for `gate check` alone, and a check of a pull request lists what it
/// judges.
#[test]
fn gate_staleness_scope_17_a_scenario_of_no_subject_and_a_pull_request_check() {
    let dir = project_owned(2, 1, &["src/a.rs"]);
    let repo = dir.path();
    // recorded first: a change that waits for its brief's approval takes no evidence
    add_evidence_ok(repo, 1, "src");
    add_evidence_ok(repo, 2, "src");
    let session = [("CANON_SESSION", "sess-stale")];
    for args in [
        &[
            "changes",
            "create",
            "--id",
            "faster-run",
            "--subject",
            "demo",
            "--title",
            "Faster",
        ][..],
        &[
            "changes",
            "link",
            "faster-run",
            "--url",
            "https://github.com/acme/app/pull/57",
        ][..],
    ] {
        let out = canon_with(repo, args, None, &session);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {}", text(&out));
    }
    commit_all(repo, "evidence");
    write(repo, "src/a.rs", "2");
    commit_all(repo, "edit");

    let owned = ids(&serde_json::json!([{ "scenarios": listed(&[1]) }]));
    let both = ids(&serde_json::json!([{ "scenarios": listed(&[1, 2]) }]));
    assert_eq!(ids(&status_list(repo)), owned);
    assert_eq!(ids(&gate_list(repo, &[])), both);
    assert_eq!(ids(&gate_list(repo, &["--change", "faster-run"])), both);
    assert_eq!(ids(&gate_list(repo, &["--pull-request", "57"])), owned);
}
