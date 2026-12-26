//! `canon-0-66-deleted-tests` (#417): `gate check` notices that the test behind a record is gone, also where the
//! report named no file. Each test is named after its scenario id (`gate.deleted-test.01..05`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const WARN: &str = "staleness:\n  mode: off\nspec_coverage:\n  require_evidence: false\n";
const REQUIRE: &str = "staleness:\n  mode: off\nspec_coverage:\n  require_evidence: false\ntest_targets:\n  mode: require\n";

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?} failed: {}", text(&out));
}

fn write(repo: &Path, path: &str, content: &str) {
    let path = repo.join(path);
    std::fs::create_dir_all(path.parent().expect("a file has a directory")).unwrap();
    std::fs::write(path, content).unwrap();
}

/// A repository with an approved `policy`, a cargo package `demo` whose library is `lib`, and the scenarios `ids`.
fn repo(policy: &str, lib: &str, ids: &[&str]) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    write(
        repo,
        "canon.yaml",
        "storage:\n  mode: local\n  attachments: git\nspecs:\n  roots:\n    - id: root\n      root: .canon/specs\nwrite:\n  promote: auto\n",
    );
    write(repo, ".canon/policy.yaml", policy);
    write(
        repo,
        ".gitignore",
        ".canon/progress.db*\n.canon/audit/\n.canon/ledger/kind=scenario/\n.canon/archive/kind=scenario/\n.canon/index/\n.canon/*.lock\n",
    );
    write(
        repo,
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    );
    write(repo, "src/lib.rs", lib);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "init"]);
    let approve = run(
        repo,
        &["policy", "approve", "--approver", "Alice", "--json"],
    );
    assert!(approve.status.success(), "{}", text(&approve));
    for id in ids {
        let created = run(
            repo,
            &[
                "scenarios",
                "create",
                "--id",
                id,
                "--title",
                id,
                "--case",
                "happy",
                "--actor",
                "impl-1",
                "--session",
                "sess-impl",
                "--json",
            ],
        );
        assert!(created.status.success(), "{id}: {}", text(&created));
    }
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "policy and scenarios"]);
    dir
}

/// Record `scenario` from a JUnit report holding `suites`, as `cargo nextest` writes one: no file named.
fn record(repo: &Path, scenario: &str, suites: &str, more: &[&str]) {
    let reports = TempDir::new().unwrap();
    let junit = reports.path().join("junit.xml");
    std::fs::write(
        &junit,
        format!("<testsuites name=\"nextest-run\">{suites}</testsuites>"),
    )
    .unwrap();
    let report = format!("junit:{}", junit.display());
    let mut args = vec![
        "evidence",
        "add",
        "--scenario",
        scenario,
        "--report",
        &report,
        "--role",
        "implementer",
        "--actor",
        "impl-1",
        "--session",
        "sess-impl",
        "--json",
    ];
    args.extend_from_slice(more);
    let added = run(repo, &args);
    assert!(added.status.success(), "{scenario}: {}", text(&added));
}

fn case(classname: &str, name: &str) -> String {
    format!("<testsuite name=\"{classname}\"><testcase classname=\"{classname}\" name=\"{name}\"/></testsuite>")
}

/// Whether `gate check` passed, and its report.
fn gate(repo: &Path) -> (bool, Value) {
    answered(run(repo, &["gate", "check", "--json"]))
}

/// The report of a `gate check` that judges `commit`, as a server asks for one.
fn gate_at(repo: &Path, commit: &str) -> Value {
    let out = hermetic::canon()
        .args(["gate", "check", "--json"])
        .env("CANON_CODE_COMMIT", commit)
        .env("CANON_RECORDS_REF", "refs/heads/main")
        .current_dir(repo)
        .output()
        .expect("spawn canon binary");
    answered(out).1
}

fn answered(out: Output) -> (bool, Value) {
    let report: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(&out)));
    (out.status.success(), report["data"].clone())
}

/// The items of the advisory `kind`; none when the check gave no such advisory.
fn advisory(report: &Value, kind: &str) -> Vec<String> {
    report["advisories"]
        .as_array()
        .expect("a gate report lists its advisories")
        .iter()
        .filter(|a| a["kind"] == kind)
        .flat_map(|a| a["items"].as_array().expect("items").iter())
        .map(|item| item.as_str().expect("an item is text").to_string())
        .collect()
}

fn violations(report: &Value) -> Vec<String> {
    report["violations"]
        .as_array()
        .expect("a gate report lists its violations")
        .iter()
        .map(|v| {
            v["line"]
                .as_str()
                .expect("a violation has a line")
                .to_string()
        })
        .collect()
}

#[test]
fn gate_deleted_test_01_a_deleted_or_renamed_test_is_listed_and_the_check_passes() {
    let lib = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn demo_one_01_adds() {}\n}\n";
    let dir = repo(WARN, lib, &["demo.one.01"]);
    let repo = dir.path();
    record(
        repo,
        "demo.one.01",
        &case("demo", "tests::demo_one_01_adds"),
        &[],
    );

    let (passed, report) = gate(repo);
    assert!(passed, "{report}");
    assert!(advisory(&report, "missing_tests").is_empty(), "{report}");
    assert!(advisory(&report, "untold_tests").is_empty(), "{report}");

    // Moved to another file, name unchanged: still the test.
    write(repo, "src/lib.rs", "mod moved;\n");
    write(repo, "src/moved.rs", "#[test]\nfn demo_one_01_adds() {}\n");
    let (passed, report) = gate(repo);
    assert!(
        passed && advisory(&report, "missing_tests").is_empty(),
        "{report}"
    );
    std::fs::remove_file(repo.join("src/moved.rs")).unwrap();

    // Renamed by adding to its name, with the old name left in a comment.
    write(
        repo,
        "src/lib.rs",
        "// was: fn demo_one_01_adds\n#[test]\nfn demo_one_01_adds_twice() {}\n",
    );
    let (passed, report) = gate(repo);
    assert!(passed, "a repository that was green stays green: {report}");
    assert_eq!(
        advisory(&report, "missing_tests"),
        ["demo.one.01 — test `tests::demo_one_01_adds` of package `demo` is nowhere in the tree"],
        "{report}"
    );
}

fn head(repo: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .output()
        .expect("spawn git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn gate_deleted_test_01_the_tree_of_a_named_commit_is_judged_not_the_working_tree() {
    let dir = repo(WARN, "mod a;\nmod z;\n", &["demo.five.01", "demo.five.02"]);
    let repo = dir.path();
    let (first, last) = (
        "#[test]\nfn demo_five_01_adds() {}\n",
        "#[test]\nfn demo_five_02_adds() {}\n",
    );
    write(repo, "src/a.rs", first);
    write(repo, "src/z.rs", last);
    record(
        repo,
        "demo.five.01",
        &case("demo", "demo_five_01_adds"),
        &[],
    );
    record(
        repo,
        "demo.five.02",
        &case("demo", "demo_five_02_adds"),
        &[],
    );
    // Two listed paths that are no file, between the files: a commit the repository does not have, and one it has.
    // Git answers each in its own shape, and the files after them must still be read as themselves.
    git(repo, &["add", "src", ".canon"]);
    for (commit, path) in [
        (
            "1111111111111111111111111111111111111111",
            "src/b_missing.rs",
        ),
        (head(repo).as_str(), "src/c_commit.rs"),
    ] {
        let entry = format!("160000,{commit},{path}");
        git(repo, &["update-index", "--add", "--cacheinfo", &entry]);
    }
    git(repo, &["commit", "-q", "-m", "both tests"]);
    let with_tests = head(repo);
    git(repo, &["rm", "-q", "--cached", "src/a.rs", "src/z.rs"]);
    git(repo, &["commit", "-q", "-m", "neither test"]);
    let without_tests = head(repo);
    let both = [
        "demo.five.01 — test `demo_five_01_adds` of package `demo` is nowhere in the tree",
        "demo.five.02 — test `demo_five_02_adds` of package `demo` is nowhere in the tree",
    ];

    // The working tree has the tests, the commit does not.
    let report = gate_at(repo, &without_tests);
    assert_eq!(advisory(&report, "missing_tests"), both, "{report}");
    let (_, report) = gate(repo);
    assert!(advisory(&report, "missing_tests").is_empty(), "{report}");

    // The commit has them, the working tree does not.
    std::fs::remove_file(repo.join("src/a.rs")).unwrap();
    std::fs::remove_file(repo.join("src/z.rs")).unwrap();
    let report = gate_at(repo, &with_tests);
    assert!(advisory(&report, "missing_tests").is_empty(), "{report}");
    assert!(advisory(&report, "untold_tests").is_empty(), "{report}");
    let (_, report) = gate(repo);
    assert_eq!(advisory(&report, "missing_tests"), both, "{report}");
}

#[test]
fn gate_deleted_test_02_what_cannot_be_looked_up_is_counted_and_never_fails() {
    let lib = "#[test]\nfn demo_two_02_moves() {}\nmade_by_a_macro!(demo_two_03_from_a_macro);\n";
    let dir = repo(REQUIRE, lib, &["demo.two.01", "demo.two.02", "demo.two.03"]);
    let repo = dir.path();
    // Another runner's report: its `classname` is no package of the tree.
    let reports = TempDir::new().unwrap();
    let junit = reports.path().join("bun.xml");
    std::fs::write(
        &junit,
        "<testsuites name=\"bun test\"><testsuite name=\"cart\"><testcase classname=\"cart\" name=\"demo.two.01 adds\"/></testsuite></testsuites>",
    )
    .unwrap();
    let added = run(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "demo.two.01",
            "--report",
            &format!("junit:{}", junit.display()),
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "sess-impl",
            "--json",
        ],
    );
    assert!(added.status.success(), "{}", text(&added));
    record(repo, "demo.two.02", &case("demo", "demo_two_02_moves"), &[]);
    record(
        repo,
        "demo.two.03",
        &case("demo", "demo_two_03_from_a_macro"),
        &[],
    );
    // The function of `demo.two.02` leaves `demo` for another package.
    write(
        repo,
        "src/lib.rs",
        "made_by_a_macro!(demo_two_03_from_a_macro);\n",
    );
    write(repo, "other/Cargo.toml", "[package]\nname = \"other\"\n");
    write(
        repo,
        "other/src/lib.rs",
        "#[test]\nfn demo_two_02_moves() {}\n",
    );

    let (passed, report) = gate(repo);
    assert!(passed, "{report}");
    assert!(advisory(&report, "missing_tests").is_empty(), "{report}");
    assert_eq!(
        advisory(&report, "untold_tests"),
        ["demo.two.01", "demo.two.02", "demo.two.03"],
        "{report}"
    );
}

#[test]
fn gate_deleted_test_03_a_rust_name_inside_a_longer_one_is_listed_for_a_record_that_names_its_file()
{
    for (policy, fails) in [(WARN, false), (REQUIRE, true)] {
        let dir = repo(
            policy,
            "#[test]\nfn demo_three_01_adds() {}\n",
            &["demo.three.01"],
        );
        let repo = dir.path();
        record(
            repo,
            "demo.three.01",
            &case("demo", "demo_three_01_adds"),
            &["--test-file", "src/lib.rs"],
        );
        let (passed, report) = gate(repo);
        assert!(
            passed && advisory(&report, "missing_tests").is_empty(),
            "{report}"
        );

        write(
            repo,
            "src/lib.rs",
            "#[test]\nfn demo_three_01_adds_twice() {}\n",
        );
        let (passed, report) = gate(repo);
        assert_eq!(passed, !fails, "{report}");
        let said = if fails {
            violations(&report)
        } else {
            advisory(&report, "missing_tests")
        };
        assert!(
            said.iter().any(|line| line
                .contains("`demo_three_01_adds` is only part of a longer word in `src/lib.rs`")),
            "{report}"
        );
    }
}

#[test]
fn gate_deleted_test_04_under_require_a_missing_test_is_stale_evidence() {
    let dir = repo(
        REQUIRE,
        "#[test]\nfn demo_four_01_adds() {}\n",
        &["demo.four.01"],
    );
    let repo = dir.path();
    record(
        repo,
        "demo.four.01",
        &case("demo", "demo_four_01_adds"),
        &[],
    );
    let (passed, report) = gate(repo);
    assert!(passed, "{report}");

    write(repo, "src/lib.rs", "");
    let (passed, report) = gate(repo);
    assert!(!passed, "{report}");
    assert!(
        violations(&report).iter().any(|line| {
            line.starts_with("stale-evidence demo.four.01 — test `demo_four_01_adds` of package `demo` is nowhere in the tree")
        }),
        "{report}"
    );
    assert!(advisory(&report, "missing_tests").is_empty(), "{report}");
}

#[test]
fn gate_deleted_test_05_a_value_canon_does_not_know_fails_the_check() {
    for section in ["test_targets:\n  mode: block\n", "test_targets:\n"] {
        // Written after the approval: `policy approve` refuses such a file itself.
        let dir = repo(WARN, "", &[]);
        write(
            dir.path(),
            ".canon/policy.yaml",
            &format!("{WARN}{section}"),
        );
        let (passed, report) = gate(dir.path());
        assert!(!passed, "{section}: {report}");
        assert!(
            violations(&report)
                .iter()
                .any(|line| line.starts_with("uncovered-cell test_targets — ")),
            "{section}: {report}"
        );
    }
}

#[cfg(unix)]
#[test]
fn gate_deleted_test_02_a_linked_source_reads_the_same_in_both_modes() {
    let dir = repo(WARN, "mod shared;\n", &["demo.six.01"]);
    let repo = dir.path();
    // What the link points at is no `.rs` file, so only the link could bring its test into the tree.
    write(repo, "shared.inc", "#[test]\nfn demo_six_01_adds() {}\n");
    std::os::unix::fs::symlink("../shared.inc", repo.join("src/shared.rs")).unwrap();
    record(
        repo,
        "demo.six.01",
        &case("demo", "shared::demo_six_01_adds"),
        &[],
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "a linked source"]);

    let (_, here) = gate(repo);
    let there = gate_at(repo, &head(repo));
    for report in [&here, &there] {
        assert!(advisory(report, "missing_tests").is_empty(), "{report}");
        assert_eq!(
            advisory(report, "untold_tests"),
            ["demo.six.01"],
            "{report}"
        );
    }
}
