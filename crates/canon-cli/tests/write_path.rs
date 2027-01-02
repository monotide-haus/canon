//! 0.16 D2 + D4 #8 through the real binary: staged writes promote on
//! write (`--promote`, `write: { promote: auto }`, `--no-promote`), the
//! readers of the scenario index refresh it when a `.feature` file
//! changed, and `.canon/audit/` stays out of git.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .env("CANON_ACTOR", "canon")
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A write command's stdout without its closing `next:` line (0.21 D2).
fn without_next(text: &str) -> String {
    text.lines()
        .filter(|line| !line.starts_with("next: "))
        .map(|line| format!("{line}\n"))
        .collect()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "canon {args:?} failed:\n{}{}",
        stdout(&out),
        stderr(&out)
    );
    out
}

fn git(repo: &Path, args: &[&str]) -> String {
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
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// `git init` + `canon init --no-policy`: a repo scaffolded by this
/// build, so `canon.yaml` carries `write: { promote: auto }`.
fn init_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["commit", "-q", "--allow-empty", "-m", "x"]);
    ok(dir.path(), &["init", "--repo", ".", "--no-policy"]);
    dir
}

/// A repo whose `canon.yaml` predates 0.16: no `write:` key, so writes
/// stay staged (`manual`).
fn manual_repo() -> tempfile::TempDir {
    let dir = init_repo();
    let yaml = std::fs::read_to_string(dir.path().join("canon.yaml")).unwrap();
    let start = yaml.find("write:\n").expect("init writes a write: section");
    std::fs::write(dir.path().join("canon.yaml"), &yaml[..start]).unwrap();
    dir
}

fn files_under(dir: PathBuf) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![dir];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files
}

fn staged(repo: &Path) -> usize {
    files_under(repo.join(".canon/ledger/_staging")).len()
}

fn committed(repo: &Path, kind: &str) -> usize {
    // Versions committed: the ledger's and the archive's.
    files_under(repo.join(format!(".canon/ledger/kind={kind}"))).len()
        + files_under(repo.join(format!(".canon/archive/kind={kind}"))).len()
}

fn scenario_records(repo: &Path) -> Vec<serde_json::Value> {
    files_under(repo.join(".canon/ledger/kind=scenario"))
        .iter()
        .chain(files_under(repo.join(".canon/archive/kind=scenario")).iter())
        .map(|p| serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap())
        .collect()
}

fn evidence(id: &str) -> Vec<&str> {
    vec![
        "evidence",
        "add",
        "--scenario",
        id,
        "--project",
        "root",
        "--class",
        "test-run",
        "--ref",
        "cargo test",
        "--role",
        "implementer",
        "--actor",
        "impl",
    ]
}

fn with<'a>(mut args: Vec<&'a str>, extra: &[&'a str]) -> Vec<&'a str> {
    args.extend_from_slice(extra);
    args
}

// ── promote on write ──

/// evidence.add.60: `--promote` stages and promotes in one run in a repo
/// with no `write:` key; `canon gate promote` afterwards has nothing to
/// do and still exits 0.
#[test]
fn promote_flag_commits_in_the_same_run_and_a_later_gate_promote_is_a_no_op() {
    let dir = manual_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );

    let out = ok(repo, &with(evidence("game.run.01"), &["--promote"]));
    let text = stdout(&out);
    assert_eq!(
        without_next(&text).lines().count(),
        1,
        "one success line:\n{text}"
    );
    assert!(
        text.contains("kind=evidence/month="),
        "the success line names the committed record:\n{text}"
    );
    assert!(
        !text.contains("canon gate promote:"),
        "a promote on write reports its own record, not a batch tally:\n{text}"
    );
    assert_eq!(staged(repo), 0);
    assert_eq!(committed(repo, "evidence"), 1);

    ok(repo, &["gate", "promote"]);
    assert_eq!(
        committed(repo, "evidence"),
        1,
        "a second promote commits nothing"
    );
}

/// evidence.add.61: an absent `write:` key keeps today's behavior — the
/// write stays staged until `canon gate promote`.
#[test]
fn without_a_write_key_a_staged_write_stays_staged() {
    let dir = manual_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );

    ok(repo, &evidence("game.run.01"));
    assert_eq!((staged(repo), committed(repo, "evidence")), (1, 0));
    ok(repo, &["gate", "promote"]);
    assert_eq!((staged(repo), committed(repo, "evidence")), (0, 1));
}

/// evidence.add.62: under `write: { promote: auto }` (what `canon init`
/// writes) every staged write promotes itself; `--no-promote` keeps one
/// write staged for `canon gate promote`.
#[test]
fn auto_promotes_every_staged_write_and_no_promote_keeps_one_staged() {
    let dir = init_repo();
    let repo = dir.path();
    let yaml = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    assert!(
        yaml.contains("write:\n") && yaml.contains("  promote: auto\n"),
        "init writes auto:\n{yaml}"
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );

    ok(repo, &evidence("game.run.01"));
    ok(
        repo,
        &[
            "findings",
            "create",
            "--change",
            "c-run",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "r",
            "--summary",
            "s",
        ],
    );
    ok(
        repo,
        &[
            "findings",
            "close",
            "c-run_1_1",
            "--disposition",
            "rejected",
            "--as",
            "reviewer",
            "--reason",
            "by design",
        ],
    );
    ok(
        repo,
        &[
            "divergences",
            "add",
            "game.run.01",
            "--project",
            "root",
            "--actor",
            "r",
            "--role",
            "reviewer",
        ],
    );
    assert_eq!(staged(repo), 0, "nothing waits for a promote");
    assert_eq!(
        (
            committed(repo, "evidence"),
            committed(repo, "finding"),
            committed(repo, "divergence")
        ),
        (1, 2, 1)
    );

    // A second, different attestation (an identical one is a repeat and writes nothing).
    ok(
        repo,
        &with(
            evidence("game.run.01"),
            &["--summary", "attested again", "--no-promote"],
        ),
    );
    assert_eq!(staged(repo), 1);
    ok(repo, &["gate", "promote"]);
    assert_eq!((staged(repo), committed(repo, "evidence")), (0, 2));
}

/// evidence.add.63 (@case:failure): a malformed `write:` section is a
/// usage error that stages nothing, and `--promote` with `--no-promote`
/// is refused by the parser.
#[test]
fn a_malformed_write_section_or_both_flags_are_refused_before_anything_is_staged() {
    let dir = manual_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    let yaml = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    std::fs::write(
        repo.join("canon.yaml"),
        format!("{yaml}write:\n  promote: always\n"),
    )
    .unwrap();

    let out = canon(repo, &evidence("game.run.01"));
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    let out = canon(
        repo,
        &[
            "findings",
            "create",
            "--change",
            "c-run",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "r",
            "--summary",
            "s",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(staged(repo), 0);

    let check = canon(repo, &["init-check", "--repo", "."]);
    assert_eq!(
        check.status.code(),
        Some(1),
        "a failed section is a failed check: CONFIG_CHECK_FAILED exits 1"
    );
    assert!(
        stdout(&check).contains("[FAIL] write:"),
        "{}",
        stdout(&check)
    );

    std::fs::write(repo.join("canon.yaml"), &yaml).unwrap();
    let out = canon(
        repo,
        &with(evidence("game.run.01"), &["--promote", "--no-promote"]),
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(staged(repo), 0);
}

/// evidence.add.65: a promote on write commits only the record its own
/// run staged. A record another author staged with `--no-promote` — an
/// attestation or a divergence candidate — stays staged until a full
/// `canon gate promote` commits it.
#[test]
fn a_promote_on_write_commits_only_its_own_record() {
    let dir = init_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );

    ok(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "game.run.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test other",
            "--role",
            "reviewer",
            "--actor",
            "other",
            "--no-promote",
        ],
    );
    assert_eq!(staged(repo), 1);
    let out = ok(repo, &evidence("game.run.01"));
    let text = stdout(&out);
    assert_eq!(
        without_next(&text).lines().count(),
        1,
        "one success line, for this run's own record:\n{text}"
    );
    assert!(text.contains("kind=evidence/"), "{text}");
    assert_eq!(
        (staged(repo), committed(repo, "evidence")),
        (1, 1),
        "the other author's record is still staged"
    );

    let stage = |actor: &str, extra: &[&str]| {
        let mut args = vec![
            "divergences",
            "add",
            "game.run.01",
            "--project",
            "root",
            "--role",
            "reviewer",
            "--actor",
            actor,
        ];
        args.extend_from_slice(extra);
        ok(repo, &args)
    };
    stage("other", &["--no-promote"]);
    assert_eq!(staged(repo), 2);
    stage("mine", &[]);
    assert_eq!(
        (staged(repo), committed(repo, "divergence")),
        (2, 1),
        "the other reviewer's candidate is still staged"
    );

    let all = ok(repo, &["gate", "promote"]);
    assert!(
        stdout(&all).contains("canon gate promote: promoted evidence=1"),
        "{}",
        stdout(&all)
    );
    ok(repo, &["gate", "promote", "--kind", "divergence"]);
    assert_eq!(
        (
            staged(repo),
            committed(repo, "evidence"),
            committed(repo, "divergence")
        ),
        (0, 2, 2)
    );
}

/// evidence.add.67: under `write: { promote: auto }` every staged write
/// prints ONE success line naming the record's committed file, never the
/// staged file promotion moved (dogfood eval 3 H2); with `--no-promote`
/// the line names the staged file and the promote that commits it:
/// `canon gate promote`.
#[test]
fn evidence_add_67_a_promoted_write_names_only_its_committed_record() {
    let dir = init_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    let writes: [(&str, Vec<&str>); 4] = [
        ("canon evidence add", evidence("game.run.01")),
        (
            "canon findings create",
            vec![
                "findings",
                "create",
                "--change",
                "c-run",
                "--round",
                "1",
                "--seq",
                "1",
                "--severity",
                "note",
                "--actor",
                "r",
                "--summary",
                "s",
            ],
        ),
        (
            "canon findings close",
            vec![
                "findings",
                "close",
                "c-run_1_1",
                "--disposition",
                "rejected",
                "--as",
                "reviewer",
                "--reason",
                "by design",
            ],
        ),
        (
            "canon divergences add",
            vec![
                "divergences",
                "add",
                "game.run.01",
                "--project",
                "root",
                "--actor",
                "r",
                "--role",
                "reviewer",
            ],
        ),
    ];
    for (command, args) in writes {
        let text = stdout(&ok(repo, &args));
        let lines: Vec<&str> = text
            .lines()
            .filter(|l| !l.starts_with("canon findings create: note") && !l.starts_with("next: "))
            .collect();
        assert_eq!(lines.len(), 1, "{command}: one success line:\n{text}");
        let path = lines[0]
            .strip_prefix(&format!("{command}: wrote "))
            .unwrap_or_else(|| panic!("{command} names what it wrote: {text}"));
        let path = path.split([' ']).next().unwrap();
        assert!(
            repo.join(".canon/ledger").join(path).is_file(),
            "{command}: {path} is the committed file"
        );
        assert!(
            !text.contains("_staging"),
            "{command}: no staged path:\n{text}"
        );
    }
    assert_eq!(staged(repo), 0);

    let kept: [(&str, Vec<&str>); 3] = [
        (
            "canon evidence add",
            with(
                evidence("game.run.01"),
                &["--summary", "attested again", "--no-promote"],
            ),
        ),
        (
            "canon findings create",
            vec![
                "findings",
                "create",
                "--change",
                "c-run",
                "--round",
                "1",
                "--seq",
                "2",
                "--severity",
                "note",
                "--actor",
                "r",
                "--summary",
                "s",
                "--no-promote",
            ],
        ),
        (
            "canon divergences add",
            vec![
                "divergences",
                "add",
                "game.run.01",
                "--project",
                "root",
                "--actor",
                "r",
                "--role",
                "reviewer",
                "--detail",
                "looked again",
                "--no-promote",
            ],
        ),
    ];
    for (command, args) in kept {
        let text = stdout(&ok(repo, &args));
        let line = text.lines().next().unwrap_or_default();
        let path = line
            .strip_prefix(&format!("{command}: staged "))
            .and_then(|rest| rest.split(' ').next())
            .unwrap_or_else(|| panic!("{command} names the staged file: {text}"));
        let staged_file = if Path::new(path).is_absolute() {
            PathBuf::from(path)
        } else {
            repo.join(".canon/ledger/_staging").join(path)
        };
        assert!(
            staged_file.is_file(),
            "{command}: {path} is the staged file"
        );
    }
    assert_eq!(staged(repo), 3);
}

// ── stale index refresh ──

/// inventory.sync.40: a command that writes refreshes the scenario index from
/// a new `.feature` file, says so in one line, and is silent once it is fresh;
/// the read commands (`status`, `gate check`) answer from the specs as they
/// are and write nothing.
#[test]
fn a_writer_refreshes_a_stale_index_once_and_a_reader_never_does() {
    let dir = init_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "subjects", "create", "--id", "runs", "--domain", "dev", "--title", "Runs", "--actor",
            "lead",
        ],
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
            "--subject",
            "runs",
        ],
    );
    assert!(
        scenario_records(repo).is_empty(),
        "scenario new writes no index record"
    );

    let out = ok(repo, &["status", "--json"]);
    assert!(
        scenario_records(repo).is_empty(),
        "status writes no index record"
    );
    let report: serde_json::Value = serde_json::from_slice::<serde_json::Value>(&out.stdout)
        .expect("stdout stays JSON")["data"]
        .clone();
    let runs = report["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "runs")
        .unwrap();
    assert_eq!(
        runs["scenarios"], 1,
        "status counts the scenario the index does not hold yet: {report}"
    );
    let gate = ok(repo, &["gate", "check"]);
    assert!(
        scenario_records(repo).is_empty(),
        "the gate writes no index record: {}",
        stderr(&gate)
    );

    ok(repo, &["artifacts", "store"]);
    assert_eq!(scenario_records(repo).len(), 1);

    ok(repo, &["artifacts", "store"]);
    assert_eq!(scenario_records(repo).len(), 1);
}

/// gate.check.80: an edited `.feature` file is re-indexed by the
/// next writer — only that file — with the record `canon inventory sync`
/// would write; the gate grades the edit meanwhile without writing it.
#[test]
fn an_edited_feature_file_is_reindexed_by_the_next_writer_and_only_that_file() {
    let dir = init_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.shop.01",
            "--title",
            "A shop opens",
            "--case",
            "failure",
        ],
    );
    ok(repo, &["inventory", "sync"]);
    assert_eq!(scenario_records(repo).len(), 2);

    let feature = files_under(repo.join(".canon/specs/kind=feature"))
        .into_iter()
        .find(|p| p.to_string_lossy().contains("run"))
        .expect("the run feature file");
    let text = std::fs::read_to_string(&feature).unwrap();
    std::fs::write(
        &feature,
        text.replace("A run ends", "A run ends at zero health"),
    )
    .unwrap();

    let gate = canon(repo, &["gate", "check"]);
    assert_eq!(
        scenario_records(repo).len(),
        2,
        "the gate writes nothing: {}",
        stderr(&gate)
    );

    ok(repo, &["artifacts", "store"]);
    let records = scenario_records(repo);
    assert_eq!(
        records.len(),
        3,
        "one new record for the edited scenario, none for the untouched one"
    );
    assert!(
        records
            .iter()
            .any(|r| r["title"] == "A run ends at zero health"),
        "{records:?}"
    );

    let indexed = scenario_records(repo).len();
    ok(repo, &["inventory", "sync"]);
    assert_eq!(
        scenario_records(repo).len(),
        indexed,
        "the refresh wrote what sync would"
    );
}

/// inventory.sync.41: `review scenario` and `subject status` see a scenario
/// that was only written, never synced — no `inventory sync` step.
#[test]
fn review_add_and_subject_status_need_no_sync_step() {
    let dir = init_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "subjects", "create", "--id", "runs", "--domain", "dev", "--title", "Runs", "--actor",
            "lead",
        ],
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
            "--subject",
            "runs",
        ],
    );
    ok(
        repo,
        &[
            "reviews",
            "scenario",
            "game.run.01",
            "--project",
            "root",
            "--original-spec-ref",
            "specs/x.feature",
            "--role",
            "reviewer",
            "--session",
            "sess-review",
            "--actor",
            "rev",
        ],
    );

    let feature = files_under(repo.join(".canon/specs/kind=feature"))
        .pop()
        .unwrap();
    let text = std::fs::read_to_string(&feature).unwrap();
    std::fs::write(&feature, text.replace("A run ends", "A run ends cleanly")).unwrap();
    ok(
        repo,
        &[
            "subjects", "move", "runs", "--to", "specced", "--actor", "lead",
        ],
    );
}

/// inventory.sync.42 (@case:failure): a root with format violations is
/// named, not refreshed, and the command still runs; a directory without
/// `canon.yaml` is never written to (a command that needs one refuses).
#[test]
fn a_root_that_cannot_sync_is_named_and_a_dir_without_canon_yaml_is_never_written() {
    let dir = init_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    let feature = files_under(repo.join(".canon/specs/kind=feature"))
        .pop()
        .unwrap();
    let text = std::fs::read_to_string(&feature).unwrap();
    // Drop the provenance comment `canon format` requires on the header.
    let broken: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("# canon:"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_ne!(
        broken, text,
        "the fixture must actually lose its provenance comments"
    );
    std::fs::write(&feature, broken).unwrap();

    canon(repo, &["artifacts", "store"]);
    assert!(
        scenario_records(repo).is_empty(),
        "an aborted root writes nothing"
    );

    let bare = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(bare.path().join(".canon/specs/kind=feature")).unwrap();
    std::fs::copy(
        &feature,
        bare.path().join(".canon/specs/kind=feature/run.feature"),
    )
    .unwrap();
    for args in [
        &["gate", "check", "--repo", "."][..],
        &["status", "--repo", "."][..],
        &["artifacts", "store", "--repo", "."][..],
    ] {
        let refused = canon(bare.path(), args);
        assert_eq!(
            refused.status.code(),
            Some(2),
            "{args:?}: {}",
            stderr(&refused)
        );
    }
    assert!(
        !bare.path().join(".canon/ledger").exists(),
        "no canon.yaml, no refresh"
    );
}

/// Every scenario index record of `repo` without its `at` stamp, sorted:
/// what two runs that wrote the same records at different instants
/// share.
fn scenario_records_without_at(repo: &Path) -> Vec<String> {
    let mut records: Vec<String> = scenario_records(repo)
        .into_iter()
        .map(|mut record| {
            record.as_object_mut().unwrap().remove("at");
            record.as_object_mut().unwrap().remove("digest");
            record.to_string()
        })
        .collect();
    records.sort();
    records
}

/// A repo with two scenarios in two `.feature` files, indexed, whose
/// `game.shop` file is then deleted; the evidence rules grade every
/// scenario for evidence.
fn repo_with_a_deleted_scenario() -> tempfile::TempDir {
    let dir = init_repo();
    let repo = dir.path();
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(
        repo,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n",
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.shop.01",
            "--title",
            "A shop opens",
            "--case",
            "failure",
        ],
    );
    ok(repo, &["inventory", "sync"]);
    let shop = files_under(repo.join(".canon/specs/kind=feature"))
        .into_iter()
        .find(|p| p.to_string_lossy().contains("shop"))
        .expect("the shop feature file");
    std::fs::remove_file(shop).unwrap();
    dir
}

/// inventory.sync.43: a scenario whose `.feature` file is deleted is a
/// change to the index like any other. A writer's refresh and a full
/// `canon inventory sync` both mark it removed with the same record; the
/// gate stops grading it and `canon query` stops listing it; adding it
/// back brings it back.
#[test]
fn a_deleted_scenario_is_removed_the_same_way_by_a_refresh_and_by_a_full_sync() {
    // One fixture, copied: two separately scaffolded repos carry
    // provenance timestamps that differ across a second boundary, and so
    // different source digests, which made the comparison below flaky.
    let refreshed = repo_with_a_deleted_scenario();
    let synced = tempfile::tempdir().unwrap();
    let copied = Command::new("cp")
        .arg("-R")
        .arg(refreshed.path().join("."))
        .arg(synced.path())
        .status()
        .unwrap();
    assert!(copied.success());

    canon(refreshed.path(), &["artifacts", "store"]);
    ok(synced.path(), &["inventory", "sync"]);
    assert_eq!(
        scenario_records_without_at(refreshed.path()),
        scenario_records_without_at(synced.path()),
        "the refresh writes exactly what a full sync writes"
    );
    assert!(
        scenario_records(synced.path())
            .iter()
            .any(|r| r["scenario_id"] == "game.shop.01" && r["removed"] == true),
        "{:?}",
        scenario_records(synced.path())
    );

    for repo in [refreshed.path(), synced.path()] {
        let indexed = scenario_records(repo).len();
        ok(repo, &["inventory", "sync"]);
        assert_eq!(
            scenario_records(repo).len(),
            indexed,
            "nothing is left for a sync to do"
        );
        let graded = stdout(&canon(repo, &["gate", "check"]));
        assert!(
            graded.contains("game.run.01") && !graded.contains("game.shop"),
            "the gate grades only the scenario still specified:\n{graded}"
        );
        let listed = stdout(&ok(repo, &["query", "--kind", "scenario", "--json"]));
        assert!(
            listed.contains("game.run.01") && !listed.contains("game.shop.01"),
            "{listed}"
        );
    }

    ok(
        refreshed.path(),
        &[
            "scenarios",
            "create",
            "--id",
            "game.shop.01",
            "--title",
            "A shop opens",
            "--case",
            "failure",
        ],
    );
    let graded = stdout(&canon(refreshed.path(), &["gate", "check"]));
    assert!(
        graded.contains("game.shop.01"),
        "a re-added scenario is graded again:\n{graded}"
    );
}

/// inventory.sync.44 (@case:failure): a root that refuses to sync marks
/// nothing removed either. Neither a writer's refresh nor a full sync
/// writes a tombstone for a root with format violations, so a half-edited
/// corpus never empties the index.
#[test]
fn a_root_that_cannot_sync_marks_no_scenario_removed() {
    let dir = repo_with_a_deleted_scenario();
    let repo = dir.path();
    let run = files_under(repo.join(".canon/specs/kind=feature"))
        .pop()
        .expect("the run feature file");
    let text = std::fs::read_to_string(&run).unwrap();
    std::fs::write(
        &run,
        text.lines()
            .filter(|l| !l.trim_start().starts_with("# canon:"))
            .map(|l| format!("{l}\n"))
            .collect::<String>(),
    )
    .unwrap();

    canon(repo, &["artifacts", "store"]);
    let sync = canon(repo, &["inventory", "sync"]);
    assert_eq!(sync.status.code(), Some(2), "{}", stdout(&sync));
    let records = scenario_records(repo);
    assert_eq!(
        records.len(),
        2,
        "no tombstone and no new generation: {records:?}"
    );
    assert!(
        records.iter().all(|r| r.get("removed").is_none()),
        "{records:?}"
    );
}

/// inventory.sync.47 (@case:failure): a root the readers' refresh cannot
/// index fails closed through one decision
/// (`canon_cli::inventory::unrefreshable_roots`): `canon gate check`
/// exits 1 with an `uncovered-cell` naming the root, the `verifying →
/// shipped` guard refuses with the same violation, and `canon status`'s
/// only step is the sync. Restoring the file lifts all three.
#[test]
fn inventory_sync_47_an_unrefreshable_root_fails_the_gate_the_ship_guard_and_status() {
    let dir = init_repo();
    let repo = dir.path();
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(
        repo,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n",
    );
    ok(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "game", "--title", "Demo", "--actor",
            "lead",
        ],
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--subject",
            "demo",
            "--case",
            "failure",
        ],
    );
    ok(repo, &evidence("game.run.01"));
    for state in ["specced", "building", "verifying"] {
        ok(
            repo,
            &["subjects", "move", "demo", "--to", state, "--actor", "lead"],
        );
    }
    let feature = files_under(repo.join(".canon/specs/kind=feature"))
        .pop()
        .unwrap();
    let clean = std::fs::read_to_string(&feature).unwrap();
    let mut lines: Vec<&str> = clean.lines().collect();
    let provenance = lines.iter().rposition(|l| l.contains("# canon:")).unwrap();
    lines.remove(provenance);
    std::fs::write(
        &feature,
        lines
            .join("\n")
            .replace("A run ends", "A run ends at zero health")
            + "\n",
    )
    .unwrap();

    let gate = canon(repo, &["gate", "check"]);
    assert_eq!(
        gate.status.code(),
        Some(1),
        "{}{}",
        stdout(&gate),
        stderr(&gate)
    );
    assert!(
        stdout(&gate).contains("uncovered-cell root")
            && stdout(&gate).contains("canon inventory sync"),
        "{}",
        stdout(&gate)
    );
    let named = feature.strip_prefix(repo).unwrap().display().to_string();
    assert!(
        stdout(&gate).contains(&named),
        "the file is named: {}",
        stdout(&gate)
    );

    let ship = canon(
        repo,
        &[
            "subjects", "move", "demo", "--to", "shipped", "--actor", "lead",
        ],
    );
    assert_eq!(ship.status.code(), Some(2), "{}", stderr(&ship));
    assert!(
        stderr(&ship).contains("uncovered-cell root"),
        "{}",
        stderr(&ship)
    );
    let doc: serde_json::Value =
        serde_json::from_slice(&ok(repo, &["status", "--json"]).stdout).unwrap();
    let report = &doc["data"];
    assert_eq!(
        report["subjects"][0]["status"], "verifying",
        "a refused ship leaves the subject: {report}"
    );
    let next = doc["meta"]["next"].as_array().unwrap();
    assert_eq!(next.len(), 1, "the sync is the only step: {report}");
    assert_eq!(next[0]["operation"], "inventory.sync");

    std::fs::write(&feature, &clean).unwrap();
    ok(
        repo,
        &[
            "subjects", "move", "demo", "--to", "shipped", "--actor", "lead",
        ],
    );
}

/// A repo whose one spec root holds a feature with a scenario and one with its `Feature:` line alone.
fn repo_with_a_stub() -> tempfile::TempDir {
    let dir = init_repo();
    ok(
        dir.path(),
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    ok(
        dir.path(),
        &[
            "features",
            "create",
            "--id",
            "game.later",
            "--title",
            "Later",
        ],
    );
    dir
}

const STUB: &str = ".canon/specs/kind=feature/area=game/later.feature";

/// A feature with no scenario yet is left out of the index, which takes the rest of its root, and fails only the change
/// it is of: here it is on the default branch, so a branch that does not touch it passes and is told of it.
#[test]
fn a_feature_with_no_scenario_is_left_out_of_the_index_and_fails_no_other_change() {
    let dir = repo_with_a_stub();
    let repo = dir.path();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "specs"]);
    git(repo, &["branch", "-M", "main"]);
    let base = git(repo, &["rev-parse", "HEAD"]).trim().to_string();

    let sync = ok(repo, &["inventory", "sync"]);
    assert!(
        stdout(&sync).contains("[left-out] kind=feature/area=game/later.feature"),
        "{}",
        stdout(&sync)
    );
    let indexed = scenario_records(repo);
    assert_eq!(indexed.len(), 1, "{indexed:?}");
    assert_eq!(indexed[0]["scenario_id"], "game.run.01");
    let doc: serde_json::Value =
        serde_json::from_slice(&ok(repo, &["inventory", "sync", "--json"]).stdout).unwrap();
    assert_eq!(doc["data"]["clean"], true, "{doc:#}");
    assert_eq!(
        doc["data"]["roots"][0]["leftOut"],
        serde_json::json!(["kind=feature/area=game/later.feature"]),
        "{doc:#}"
    );

    git(repo, &["checkout", "-qb", "unrelated"]);
    std::fs::write(repo.join("notes.txt"), "hello\n").unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "notes"]);
    // a CI clone has no index: the root is indexed from its files
    std::fs::remove_dir_all(repo.join(".canon/ledger/kind=scenario")).unwrap();
    let range = format!("{base}..HEAD");
    for args in [&["gate", "check"][..], &["gate", "check", "--diff", &range]] {
        let gate = ok(repo, args);
        assert!(
            stdout(&gate).contains("advisory:") && stdout(&gate).contains(STUB),
            "{args:?}: {}",
            stdout(&gate)
        );
    }
}

/// The change that holds the stub fails, by the working tree and by the range of its commits, and passes with the first
/// scenario.
#[test]
fn the_gate_of_the_change_that_holds_a_feature_with_no_scenario_fails_and_names_it() {
    let dir = init_repo();
    let repo = dir.path();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "init"]);
    git(repo, &["branch", "-M", "main"]);
    let base = git(repo, &["rev-parse", "HEAD"]).trim().to_string();
    git(repo, &["checkout", "-qb", "later"]);
    ok(
        repo,
        &[
            "features",
            "create",
            "--id",
            "game.later",
            "--title",
            "Later",
        ],
    );
    let fails = |args: &[&str]| {
        let gate = canon(repo, args);
        assert_eq!(
            gate.status.code(),
            Some(1),
            "{args:?}: {}{}",
            stdout(&gate),
            stderr(&gate)
        );
        assert!(
            stdout(&gate).contains("uncovered-cell root") && stdout(&gate).contains(STUB),
            "{args:?}: {}",
            stdout(&gate)
        );
    };
    // new in the working tree
    fails(&["gate", "check"]);
    // committed on its branch
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "stub"]);
    fails(&["gate", "check"]);
    let range = format!("{base}..HEAD");
    fails(&["gate", "check", "--diff", &range]);

    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.later.01",
            "--title",
            "It comes",
            "--case",
            "failure",
        ],
    );
    let gate = ok(repo, &["gate", "check"]);
    assert!(
        !stdout(&gate).contains("no scenario yet"),
        "{}",
        stdout(&gate)
    );
}

/// A feature file whose scenarios were taken out is no fresh one while the index still has them: its root is refused and
/// the file named, by the sync, the gate and the check of a pull request, so that no scenario leaves the index unsaid.
/// Restoring the file or removing it goes on as ever.
#[test]
fn an_emptied_feature_file_refuses_its_root_and_is_named() {
    let dir = init_repo();
    let repo = dir.path();
    for args in [
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ][..],
        &[
            "subjects", "create", "--id", "demo", "--domain", "game", "--title", "Demo",
        ],
        &[
            "changes",
            "create",
            "--id",
            "tidy",
            "--subject",
            "demo",
            "--title",
            "Tidy",
            "--change-kind",
            "fix",
            "--actor",
            "planner",
            "--session",
            "plan-1",
        ],
        &[
            "changes",
            "link",
            "tidy",
            "--url",
            "https://github.com/acme/widget/pull/9",
            "--actor",
            "impl",
            "--session",
            "impl-1",
        ],
        &["inventory", "sync"],
    ] {
        ok(repo, args);
    }
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "specs"]);
    let file = ".canon/specs/kind=feature/area=game/run.feature";
    let clean = std::fs::read_to_string(repo.join(file)).unwrap();
    let header: String = clean
        .lines()
        .take(2)
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(repo.join(file), header).unwrap();

    // the sync refuses the call, the gate fails its check
    for (args, code) in [
        (&["inventory", "sync"][..], 2),
        (&["gate", "check"], 1),
        (&["gate", "check", "--pull-request", "acme/widget#9"], 1),
    ] {
        let out = canon(repo, args);
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args:?}: {}{}",
            stdout(&out),
            stderr(&out)
        );
        assert!(
            stdout(&out).contains("kind=feature/area=game/run.feature"),
            "{args:?}: {}",
            stdout(&out)
        );
    }
    let records = scenario_records(repo);
    assert!(
        records.len() == 1 && records[0].get("removed").is_none(),
        "a refused root writes no tombstone: {records:?}"
    );

    std::fs::write(repo.join(file), &clean).unwrap();
    ok(repo, &["inventory", "sync"]);
    std::fs::remove_file(repo.join(file)).unwrap();
    ok(repo, &["inventory", "sync"]);
    assert!(
        scenario_records(repo).iter().any(|r| r["removed"] == true),
        "a removed file's scenarios are marked removed"
    );
}

/// A clone has no scenario index, so git alone tells an emptied file: with the history, by the scenarios the file held at
/// an earlier commit; a shallow clone cannot tell what the branch changed, and the file fails there too.
#[test]
fn an_emptied_feature_file_fails_the_gate_of_a_full_and_of_a_shallow_clone() {
    let origin = init_repo();
    let repo = origin.path();
    git(repo, &["branch", "-M", "main"]);
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "specs"]);
    let file = ".canon/specs/kind=feature/area=game/run.feature";
    let clean = std::fs::read_to_string(repo.join(file)).unwrap();
    let header: String = clean
        .lines()
        .take(2)
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(repo.join(file), header).unwrap();
    git(repo, &["commit", "-q", "-am", "empty"]);

    let clones = tempfile::tempdir().unwrap();
    let url = format!("file://{}", repo.display());
    git(clones.path(), &["clone", "-q", &url, "full"]);
    git(
        clones.path(),
        &["clone", "-q", "--depth", "1", &url, "shallow"],
    );
    for (clone, why) in [
        ("full", "held scenarios at an earlier commit"),
        ("shallow", "in a shallow clone"),
    ] {
        let gate = canon(&clones.path().join(clone), &["gate", "check"]);
        assert_eq!(
            gate.status.code(),
            Some(1),
            "{clone}: {}{}",
            stdout(&gate),
            stderr(&gate)
        );
        assert!(
            stdout(&gate).contains(file) && stdout(&gate).contains(why),
            "{clone}: {}",
            stdout(&gate)
        );
    }
}

/// With `canon.yaml` below the top of the git work tree, the range and the working tree name files from the top: the
/// change that adds the stub fails all the same.
#[test]
fn a_feature_with_no_scenario_below_the_top_of_the_work_tree_fails_its_change() {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    git(top, &["init", "-q"]);
    git(top, &["commit", "-q", "--allow-empty", "-m", "x"]);
    git(top, &["branch", "-M", "main"]);
    let app = top.join("app");
    std::fs::create_dir(&app).unwrap();
    ok(&app, &["init", "--repo", ".", "--no-policy"]);
    git(top, &["add", "-A"]);
    git(top, &["commit", "-q", "-m", "init"]);
    let base = git(top, &["rev-parse", "HEAD"]).trim().to_string();
    git(top, &["checkout", "-qb", "later"]);
    ok(
        &app,
        &[
            "features",
            "create",
            "--id",
            "game.later",
            "--title",
            "Later",
        ],
    );
    let range = format!("{base}..HEAD");
    let fails = |args: &[&str]| {
        let gate = canon(&app, args);
        assert_eq!(
            gate.status.code(),
            Some(1),
            "{args:?}: {}{}",
            stdout(&gate),
            stderr(&gate)
        );
        assert!(stdout(&gate).contains(STUB), "{args:?}: {}", stdout(&gate));
    };
    fails(&["gate", "check"]);
    git(top, &["add", "-A"]);
    git(top, &["commit", "-q", "-m", "stub"]);
    fails(&["gate", "check"]);
    fails(&["gate", "check", "--diff", &range]);
}

/// A scenario or a rule written with a keyword the scan reads no header from is not "no scenario yet": the root is refused,
/// so that nothing is left out of the index unsaid.
#[test]
fn a_feature_written_with_another_gherkin_keyword_is_refused_not_left_out() {
    let dir = init_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "features",
            "create",
            "--id",
            "game.later",
            "--title",
            "Later",
        ],
    );
    let stub = std::fs::read_to_string(repo.join(STUB)).unwrap();
    for keyword in ["Example", "Scenario Template", "Rule"] {
        std::fs::write(
            repo.join(STUB),
            format!("{stub}\n  {keyword}: it comes\n    Given a step\n"),
        )
        .unwrap();
        let sync = canon(repo, &["inventory", "sync"]);
        assert_eq!(sync.status.code(), Some(2), "{keyword}: {}", stdout(&sync));
        assert!(
            stdout(&sync).contains("ABORTED") && !stdout(&sync).contains("[left-out]"),
            "{keyword}: {}",
            stdout(&sync)
        );
    }
}

/// What fails the gate of a change stops its ship too.
#[test]
fn a_subject_does_not_ship_while_the_change_holds_a_feature_with_no_scenario() {
    let dir = init_repo();
    let repo = dir.path();
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(
        repo,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n",
    );
    ok(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "game", "--title", "Demo", "--actor",
            "lead",
        ],
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--subject",
            "demo",
            "--case",
            "failure",
        ],
    );
    ok(repo, &evidence("game.run.01"));
    for state in ["specced", "building", "verifying"] {
        ok(
            repo,
            &["subjects", "move", "demo", "--to", state, "--actor", "lead"],
        );
    }
    ok(
        repo,
        &[
            "features",
            "create",
            "--id",
            "game.later",
            "--title",
            "Later",
        ],
    );
    let ship = [
        "subjects", "move", "demo", "--to", "shipped", "--actor", "lead",
    ];
    let refused = canon(repo, &ship);
    assert_eq!(refused.status.code(), Some(2), "{}", stderr(&refused));
    assert!(stderr(&refused).contains(STUB), "{}", stderr(&refused));

    std::fs::remove_file(repo.join(STUB)).unwrap();
    ok(repo, &ship);
}

/// inventory.sync.45: `canon inventory sync` and every writer's refresh
/// take the repo's scenario-index lock, and a writer that waited checks
/// staleness again before writing. Deterministic: the test holds the
/// lock itself, starts two syncs and two refreshing writers against one
/// stale index, sees that none of them writes while it holds the lock,
/// releases it — and the index ends with one record per scenario,
/// written by exactly one of the four.
#[test]
fn concurrent_syncs_and_refreshes_write_each_index_record_once() {
    let dir = init_repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.shop.01",
            "--title",
            "A shop opens",
            "--case",
            "failure",
        ],
    );

    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(repo.join(".canon/scenario-index.lock"))
        .unwrap();
    lock.lock().unwrap();
    let spawn = |args: &[&str]| {
        hermetic::canon()
            .args(args)
            .env("CANON_ACTOR", "canon")
            .current_dir(repo)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn canon")
    };
    let children = [
        spawn(&["inventory", "sync"]),
        spawn(&["inventory", "sync"]),
        spawn(&["artifacts", "store"]),
        spawn(&["artifacts", "store"]),
    ];
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(
        scenario_records(repo).is_empty(),
        "nothing writes the index while another process holds the lock"
    );
    lock.unlock().unwrap();
    drop(lock);

    let outputs: Vec<Output> = children
        .into_iter()
        .map(|child| child.wait_with_output().unwrap())
        .collect();
    for sync in &outputs[..2] {
        assert!(sync.status.success(), "{}{}", stdout(sync), stderr(sync));
    }
    assert_eq!(
        scenario_records(repo).len(),
        2,
        "one record per scenario: {:?}",
        scenario_records(repo)
    );
}

// ── #8: the audit log stays out of git ──

/// authoring.init.70: `canon init` ignores `.canon/audit/` (#8), so a
/// fresh init followed by a query leaves `git status` clean.
#[test]
fn a_fresh_init_then_a_query_leaves_git_status_clean() {
    let dir = init_repo();
    let repo = dir.path();
    let gitignore = std::fs::read_to_string(repo.join(".gitignore")).unwrap();
    assert!(
        gitignore.lines().any(|l| l.trim() == ".canon/audit/"),
        "{gitignore}"
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "init"]);

    ok(repo, &["query", "--kind", "subject"]);
    assert!(
        repo.join(".canon/audit/access.jsonl").is_file(),
        "the query was audited"
    );
    assert_eq!(
        git(repo, &["status", "--porcelain"]),
        "",
        "the audit log must not show up as untracked"
    );
}

/// authoring.init.71: `canon init` also ignores the derived scenario
/// index, so a writer's refresh after a committed `.feature` edit leaves
/// `git status` clean too.
#[test]
fn the_scenario_index_a_writer_rebuilds_stays_out_of_git() {
    let dir = init_repo();
    let repo = dir.path();
    let gitignore = std::fs::read_to_string(repo.join(".gitignore")).unwrap();
    assert!(
        gitignore
            .lines()
            .any(|l| l.trim() == ".canon/ledger/kind=scenario/"),
        "{gitignore}"
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "spec"]);

    ok(repo, &["artifacts", "store"]);
    assert_eq!(scenario_records(repo).len(), 1);
    ok(repo, &["query", "--kind", "subject"]);
    assert_eq!(
        git(repo, &["status", "--porcelain"]),
        "",
        "neither the rebuilt index nor the audit log shows up as untracked"
    );
}

/// authoring.init.72: `canon init` ignores the scenario-index lock file,
/// so the lock a writer's refresh leaves behind never shows up in `git
/// status`.
#[test]
fn the_scenario_index_lock_stays_out_of_git() {
    let dir = init_repo();
    let repo = dir.path();
    let gitignore = std::fs::read_to_string(repo.join(".gitignore")).unwrap();
    assert!(
        gitignore
            .lines()
            .any(|l| l.trim() == ".canon/scenario-index.lock"),
        "{gitignore}"
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "spec"]);

    ok(repo, &["artifacts", "store"]);
    assert!(
        repo.join(".canon/scenario-index.lock").is_file(),
        "the refresh took the lock"
    );
    assert_eq!(
        git(repo, &["status", "--porcelain"]),
        "",
        "the lock file must not show up as untracked"
    );
}
