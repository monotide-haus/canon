//! Scenario numbers and batches of closings (#467, #468).
//!
//! Each test is named after its scenario id (`authoring.scaffold.17..20`, `scenario.retire.03..08`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{
    Actor, Divergence, DivergenceFields, DivergenceStatus, Envelope, EvidenceRecord,
    EvidenceVerdict, ProjectId, ProvenanceRef, RecordActivity, RecordKind, Review, RoleId,
    ScenarioId, SessionId, Sha, TotalOrder,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use tempfile::TempDir;

const SURFACE: &str = ".canon/specs/kind=feature/area=demo/one.feature";

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn answer(repo: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let out = run(repo, args);
    let body = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{args:?}: stdout is not JSON ({e}): {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code(), body)
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let (exit, body) = answer(repo, args);
    assert_eq!(exit, Some(0), "{args:?}: {body}");
    body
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
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repository of the spec roots `root` and `other` whose policy asks for evidence and a failure case.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    std::fs::write(
        repo.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nspecs:\n  roots:\n    - id: root\n      root: .canon/specs\n    - id: other\n      root: other/specs\nwrite:\n  promote: auto\n",
    )
    .unwrap();
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(
        repo,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n",
    );
    std::fs::write(
        repo.join(".gitignore"),
        ".canon/progress.db*\n.canon/audit/\n.canon/ledger/kind=scenario/\n.canon/archive/kind=scenario/\n.canon/index/\n.canon/*.lock\n",
    )
    .unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "init"]);
    ok(
        repo,
        &["policy", "approve", "--approver", "Alice", "--json"],
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "approve policy"]);
    dir
}

fn create_args<'a>(id: &'a str, case: &'a str, project: &'a str) -> [&'a str; 15] {
    [
        "scenarios",
        "create",
        "--id",
        id,
        "--title",
        id,
        "--case",
        case,
        "--project",
        project,
        "--actor",
        "impl-1",
        "--session",
        "sess-impl",
        "--json",
    ]
}

fn create(repo: &Path, id: &str, case: &str) {
    ok(repo, &create_args(id, case, "root"));
}

fn attest(repo: &Path, id: &str) {
    ok(
        repo,
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            id,
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "sess-impl",
            "--json",
        ],
    );
}

/// What `canon scenarios retire` would keep of `id`, asked as a preview.
fn records_of(repo: &Path, id: &str) -> Value {
    ok(
        repo,
        &[
            "scenarios",
            "retire",
            id,
            "--project",
            "root",
            "--reason",
            "asked",
            "--approver",
            "Alice",
            "--dry-run",
            "--json",
        ],
    )["data"]["recordsKept"]
        .clone()
}

/// Every file of the repository but git's own and the derived record index, with its bytes.
fn tree(repo: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    records::files_below(repo)
        .into_iter()
        .filter_map(|path| {
            let inside = path.strip_prefix(repo).unwrap();
            (!inside.starts_with(".git") && !records::is_derived_index(inside)).then(|| {
                let bytes = std::fs::read(&path).unwrap();
                (inside.to_path_buf(), bytes)
            })
        })
        .collect()
}

/// `feature` without the block of the scenario `id`, and the block.
fn without(feature: &str, id: &str) -> (String, String) {
    let tag = feature.find(&format!("@{id}\n")).expect("the scenario");
    let start = feature[..tag].rfind("  # canon:").expect("its provenance");
    let end = feature[tag..]
        .find("  # canon:")
        .map_or(feature.len(), |at| tag + at);
    (
        format!("{}{}", &feature[..start], &feature[end..]),
        feature[start..end].to_string(),
    )
}

/// `demo.one.01` with evidence and `demo.one.02`, the block of the first then removed from the file; the block.
fn removed_with_evidence() -> (TempDir, String) {
    let dir = repo();
    let r = dir.path();
    create(r, "demo.one.01", "happy");
    create(r, "demo.one.02", "failure");
    attest(r, "demo.one.01");
    let feature = std::fs::read_to_string(r.join(SURFACE)).unwrap();
    let (kept, block) = without(&feature, "demo.one.01");
    std::fs::write(r.join(SURFACE), kept).unwrap();
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "remove demo.one.01"]);
    (dir, block)
}

/// Whether `canon gate check` names `id` in a violation.
fn gate_names(repo: &Path, id: &str) -> bool {
    let (_, body) = answer(repo, &["gate", "check", "--json"]);
    body["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("{body}"))
        .iter()
        .any(|violation| violation.to_string().contains(id))
}

#[test]
fn authoring_scaffold_17_a_number_that_records_name_is_refused_with_the_number_to_use() {
    let (dir, _) = removed_with_evidence();
    let r = dir.path();
    let before = tree(r);

    let (exit, body) = answer(r, &create_args("demo.one.01", "happy", "root"));
    assert_eq!(exit, Some(2), "{body}");
    let error = &body["error"];
    assert_eq!(error["code"], "SCENARIO_CONFLICT", "{body}");
    assert_eq!(error["reason"], "NUMBER_HAS_RECORDS", "{body}");
    assert_eq!(error["field"], "/id", "{body}");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("1 record(s)"), "{message}");
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(hint.contains("`demo.one.03`"), "{hint}");
    assert!(hint.contains("from git"), "{hint}");
    assert!(hint.contains("keeps its records"), "{hint}");
    assert_eq!(tree(r), before);
}

#[test]
fn authoring_scaffold_18_the_offered_number_counts_no_evidence_and_the_block_put_back_keeps_its_own()
 {
    let (dir, block) = removed_with_evidence();
    let r = dir.path();

    let (_, refused) = answer(r, &create_args("demo.one.01", "happy", "root"));
    let hint = refused["error"]["hint"]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("{refused}"));
    let offered = hint
        .split('`')
        .find(|word| word.starts_with("demo.one."))
        .unwrap_or_else(|| panic!("{hint}"));
    assert_ne!(offered, "demo.one.01", "{hint}");
    create(r, offered, "happy");
    let kept = records_of(r, offered);
    assert_eq!(
        kept,
        json!({"evidence": 0, "reviews": 0, "divergences": 0}),
        "{kept}"
    );
    assert!(gate_names(r, offered), "it has no evidence");

    let feature = std::fs::read_to_string(r.join(SURFACE)).unwrap();
    std::fs::write(r.join(SURFACE), format!("{feature}\n{block}")).unwrap();
    assert_eq!(records_of(r, "demo.one.01")["evidence"], 1);
    assert!(!gate_names(r, "demo.one.01"), "its evidence counts again");
}

fn envelope(kind: RecordKind, activity: RecordActivity, seconds: i64) -> Envelope {
    let actor = Actor::new("rev-1", RoleId::parse("reviewer").unwrap())
        .with_session(SessionId::parse("s-rev").unwrap());
    Envelope::current(kind, Utc::now() + Duration::seconds(seconds), actor).with_activity(activity)
}

fn write_evidence(repo: &Path, id: &str, project: &str, activity: RecordActivity, seconds: i64) {
    let record = EvidenceRecord::new(
        envelope(RecordKind::Evidence, activity, seconds),
        None,
        Some(ScenarioId::parse(id).unwrap()),
        None,
        EvidenceVerdict::Faithful,
    )
    .with_project_id(ProjectId::parse(project).unwrap());
    GitTier::new(repo.join(".canon/ledger"))
        .write(&record)
        .unwrap();
}

fn write_review(repo: &Path, id: &str) {
    let review = Review::new(
        envelope(RecordKind::Review, RecordActivity::ScenarioReview, 0),
        ProjectId::parse("root").unwrap(),
        ScenarioId::parse(id).unwrap(),
        "rev-1",
        "0".repeat(40),
        ProvenanceRef::OriginalSpecRef("docs/prd.md".into()),
    );
    GitTier::new(repo.join(".canon/ledger"))
        .write(&review)
        .unwrap();
}

fn write_divergence(repo: &Path, id: &str) {
    let divergence = Divergence::new(DivergenceFields {
        envelope: Envelope::current(
            RecordKind::Divergence,
            Utc::now(),
            Actor::new("rev-1", RoleId::parse("reviewer").unwrap()),
        ),
        project_id: ProjectId::parse("root").unwrap(),
        scenario_id: ScenarioId::parse(id).unwrap(),
        sha: Sha::parse("b".repeat(40)).unwrap(),
        status: DivergenceStatus::Resolved,
        run_seq: TotalOrder::new(1),
        round: 1,
        reviewer: "rev-1".into(),
        detail: String::new(),
    });
    GitTier::new(repo.join(".canon/ledger"))
        .write(&divergence)
        .unwrap();
}

#[test]
fn authoring_scaffold_19_every_kind_of_record_takes_a_number_archived_ones_too_in_its_spec_root() {
    let dir = repo();
    let r = dir.path();
    write_review(r, "demo.one.01");
    write_evidence(r, "demo.one.02", "root", RecordActivity::Audit, 0);
    write_divergence(r, "demo.one.03");
    // the older of two attestations goes to the archive; without the newer only the archive names the number
    write_evidence(r, "demo.one.04", "root", RecordActivity::Verification, -20);
    write_evidence(r, "demo.one.04", "root", RecordActivity::Verification, -10);
    assert_eq!(
        records::record_files(&r.join(".canon/archive/kind=evidence")).len(),
        1
    );
    for file in records::record_files(&r.join(".canon/ledger/kind=evidence")) {
        let names_it = records::records_in(&file)
            .iter()
            .any(|record| record["scenario_id"] == "demo.one.04");
        if names_it {
            std::fs::remove_file(file).unwrap();
        }
    }
    write_evidence(r, "demo.one.05", "other", RecordActivity::Verification, 0);
    create(r, "demo.one.06", "failure");

    for id in ["demo.one.01", "demo.one.02", "demo.one.03", "demo.one.04"] {
        let before = tree(r);
        let (exit, body) = answer(r, &create_args(id, "happy", "root"));
        assert_eq!(exit, Some(2), "{id}: {body}");
        assert_eq!(
            body["error"]["reason"], "NUMBER_HAS_RECORDS",
            "{id}: {body}"
        );
        // 05 is named by a record of the other root alone, 06 by a scenario
        let hint = body["error"]["hint"]["text"].as_str().unwrap();
        assert!(hint.contains("`demo.one.05`"), "{id}: {hint}");
        assert_eq!(tree(r), before, "{id}");
    }
    create(r, "demo.one.05", "happy");

    write_evidence(r, "demo.one.07", "other", RecordActivity::Verification, 0);
    let (_, body) = answer(r, &create_args("demo.one.07", "happy", "other"));
    assert_eq!(body["error"]["reason"], "NUMBER_HAS_RECORDS", "{body}");
    // the other root's own next number: 05 is a scenario now, 06 too
    let hint = body["error"]["hint"]["text"].as_str().unwrap();
    assert!(hint.contains("`demo.one.08`"), "{hint}");
}

#[test]
fn authoring_scaffold_20_a_batch_of_creations_stops_at_the_number_that_records_name() {
    let (dir, _) = removed_with_evidence();
    let r = dir.path();
    let element = |id: &str| json!({"id": id, "title": id, "project": "root"});
    let batch = json!([
        element("demo.one.03"),
        element("demo.one.01"),
        element("demo.one.07")
    ])
    .to_string();

    let (exit, body) = answer(r, &["scenarios", "create", "--input", &batch, "--json"]);
    assert_eq!(exit, Some(1), "{body}");
    assert_eq!(body["error"]["code"], "BATCH_INCOMPLETE", "{body}");
    assert_eq!(body["error"]["field"], "/1", "{body}");
    let items = body["data"]["items"].as_array().unwrap();
    let statuses: Vec<&str> = items.iter().filter_map(|i| i["status"].as_str()).collect();
    assert_eq!(statuses, ["written", "failed", "skipped"], "{body}");
    assert_eq!(items[1]["error"]["reason"], "NUMBER_HAS_RECORDS", "{body}");
    assert_eq!(items[1]["error"]["field"], "/1/id", "{body}");
    let hint = items[1]["error"]["hint"]["text"].as_str().unwrap();
    assert!(hint.contains("`demo.one.04`"), "{hint}");
    let feature = std::fs::read_to_string(r.join(SURFACE)).unwrap();
    assert!(feature.contains("@demo.one.03\n"), "{feature}");
    assert!(
        !feature.contains("@demo.one.01\n") && !feature.contains("@demo.one.07\n"),
        "{feature}"
    );
}

/// `demo.two.01` and `.02` happy and `.03` failure, and `demo.new.01` and `.02` to supersede them by.
fn surface() -> TempDir {
    let dir = repo();
    let r = dir.path();
    for (id, case) in [
        ("demo.two.01", "happy"),
        ("demo.two.02", "happy"),
        ("demo.two.03", "failure"),
        ("demo.new.01", "happy"),
        ("demo.new.02", "failure"),
    ] {
        create(r, id, case);
    }
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "scenarios"]);
    dir
}

const LEAVES: [&str; 2] = ["retire", "supersede"];

fn element(leaf: &str, id: &str) -> Value {
    let mut element =
        json!({"id": id, "project": "root", "reason": "removed", "approver": "Alice"});
    if leaf == "supersede" {
        element["by"] = json!(["demo.new.01"]);
    }
    element
}

/// `canon scenarios <leaf>` of the numbers `numbers` of `demo.two`, as one batch.
fn close(repo: &Path, leaf: &str, numbers: &[&str], preview: bool) -> (Option<i32>, Value) {
    let elements: Vec<Value> = numbers
        .iter()
        .map(|number| element(leaf, &format!("demo.two.{number}")))
        .collect();
    let batch = Value::Array(elements).to_string();
    let mut args = vec!["scenarios", leaf, "--input", &batch, "--json"];
    if preview {
        args.push("--dry-run");
    }
    answer(repo, &args)
}

fn closed(repo: &Path) -> usize {
    records::record_files(&repo.join(".canon/ledger/kind=scenario_state")).len()
}

fn statuses(body: &Value) -> Vec<&str> {
    body["data"]["items"]
        .as_array()
        .unwrap_or_else(|| panic!("{body}"))
        .iter()
        .filter_map(|item| item["status"].as_str())
        .collect()
}

#[test]
fn scenario_retire_03_a_batch_that_closes_a_whole_surface_is_written_in_any_order() {
    for leaf in LEAVES {
        let dir = surface();
        let r = dir.path();
        let before = tree(r);
        let (exit, body) = close(r, leaf, &["03", "01", "02"], true);
        assert_eq!(exit, Some(0), "{leaf}: {body}");
        assert_eq!(statuses(&body), ["written"; 3], "{leaf}: {body}");
        assert_eq!(body["data"]["items"][0]["data"]["dryRun"], true, "{body}");
        assert_eq!(tree(r), before, "{leaf}: a preview writes nothing");

        let (exit, body) = close(r, leaf, &["03", "01", "02"], false);
        assert_eq!(exit, Some(0), "{leaf}: {body}");
        assert_eq!(statuses(&body), ["written"; 3], "{leaf}: {body}");
        assert_eq!(closed(r), 3, "{leaf}");

        // the failure scenario stays on the surface
        for order in [["01", "02"], ["02", "01"]] {
            let dir = surface();
            let (exit, body) = close(dir.path(), leaf, &order, false);
            assert_eq!(exit, Some(0), "{leaf} {order:?}: {body}");
            assert_eq!(closed(dir.path()), 2, "{leaf} {order:?}");
        }
    }
}

#[test]
fn scenario_retire_04_a_batch_that_leaves_a_surface_without_its_failure_case_closes_nothing() {
    for leaf in LEAVES {
        let dir = surface();
        let r = dir.path();
        let before = tree(r);
        for (order, at) in [(["03", "01"], "/0"), (["01", "03"], "/1")] {
            for preview in [false, true] {
                let (exit, body) = close(r, leaf, &order, preview);
                let said = format!("{leaf} {order:?} preview {preview}: {body}");
                assert_eq!(exit, Some(2), "{said}");
                assert_eq!(body["error"]["code"], "SCENARIO_CONFLICT", "{said}");
                assert_eq!(body["error"]["reason"], "MISSING_REQUIRED_CASE", "{said}");
                assert_eq!(body["error"]["field"], at, "{said}");
                assert_eq!(tree(r), before, "{said}");
            }
        }

        let single = element(leaf, "demo.two.03").to_string();
        let (exit, body) = answer(r, &["scenarios", leaf, "--input", &single, "--json"]);
        assert_eq!(exit, Some(2), "{leaf}: {body}");
        assert_eq!(body["error"]["reason"], "MISSING_REQUIRED_CASE", "{body}");
        assert_eq!(tree(r), before, "{leaf}");
    }
}

#[test]
fn scenario_retire_05_one_refused_element_leaves_every_element_unwritten() {
    for leaf in LEAVES {
        let dir = surface();
        let r = dir.path();
        let before = tree(r);
        for preview in [false, true] {
            let (exit, body) = close(r, leaf, &["03", "01", "02", "09"], preview);
            let said = format!("{leaf} preview {preview}: {body}");
            assert_eq!(exit, Some(2), "{said}");
            assert_eq!(body["error"]["code"], "SCENARIO_NOT_FOUND", "{said}");
            assert_eq!(body["error"]["field"], "/3/id", "{said}");
            assert_eq!(tree(r), before, "{said}");
        }
    }
}

/// One retirement of `id` in the repository `repo` names; without one, in the repository the call runs in.
fn retirement(repo: Option<&str>, id: &str, reason: &str) -> Value {
    let mut element = json!({"id": id, "project": "root", "reason": reason, "approver": "Alice"});
    if let Some(repo) = repo {
        element["repo"] = json!(repo);
    }
    element
}

fn retire_batch(repo: &Path, elements: &[Value]) -> (Option<i32>, Value) {
    let batch = json!(elements).to_string();
    answer(repo, &["scenarios", "retire", "--input", &batch, "--json"])
}

#[test]
fn scenario_retire_06_elements_that_spell_one_repository_two_ways_are_judged_together() {
    let dir = surface();
    let r = dir.path();
    let before = tree(r);
    let spelled = "./.canon/..";

    let (exit, body) = retire_batch(
        r,
        &[
            retirement(None, "demo.new.01", "first"),
            retirement(Some(spelled), "demo.new.01", "second"),
        ],
    );
    assert_eq!(exit, Some(2), "{body}");
    assert_eq!(body["error"]["reason"], "ALREADY_CLOSED", "{body}");
    assert_eq!(body["error"]["field"], "/1", "{body}");
    assert_eq!(tree(r), before);

    let (exit, body) = retire_batch(
        r,
        &[
            retirement(None, "demo.new.02", "gone"),
            retirement(Some(spelled), "demo.new.01", "gone"),
        ],
    );
    assert_eq!(exit, Some(0), "{body}");
    assert_eq!(statuses(&body), ["written"; 2], "{body}");
    assert_eq!(closed(r), 2);
}

#[test]
fn scenario_retire_07_an_element_whose_records_cannot_be_judged_here_stops_the_batch_unwritten() {
    let dir = surface();
    let r = dir.path();
    let before = tree(r);
    let elsewhere = TempDir::new().unwrap();
    let there = elsewhere.path().to_str().unwrap();
    for (config, code, reason) in [
        (
            "remote:\n  url: https://canon.invalid\n",
            "CONFIG_INVALID",
            "STORAGE",
        ),
        (
            "remote:\n  url: https://canon.invalid\n  repository: acme/shop\n",
            "INPUT_INVALID",
            "CONSTRAINT",
        ),
    ] {
        std::fs::write(elsewhere.path().join("canon.yaml"), config).unwrap();
        let (exit, body) = retire_batch(
            r,
            &[
                retirement(None, "demo.new.01", "gone"),
                retirement(Some(there), "demo.new.01", "gone"),
            ],
        );
        assert_eq!(exit, Some(2), "{body}");
        assert_eq!(body["error"]["code"], code, "{body}");
        assert_eq!(body["error"]["reason"], reason, "{body}");
        let field = body["error"]["field"].as_str().unwrap();
        assert!(field == "/1" || field.starts_with("/1/"), "{body}");
        assert_eq!(tree(r), before, "{config}");
    }

    let other = surface();
    let there = other.path().to_str().unwrap();
    let theirs = tree(other.path());
    let (exit, body) = retire_batch(
        r,
        &[
            retirement(None, "demo.new.01", "gone"),
            retirement(Some(there), "demo.new.09", "gone"),
        ],
    );
    assert_eq!(exit, Some(2), "{body}");
    assert_eq!(body["error"]["code"], "SCENARIO_NOT_FOUND", "{body}");
    assert_eq!((tree(r), tree(other.path())), (before, theirs));

    let (exit, body) = retire_batch(
        r,
        &[
            retirement(None, "demo.new.01", "gone"),
            retirement(Some(there), "demo.new.01", "gone"),
        ],
    );
    assert_eq!(exit, Some(0), "{body}");
    assert_eq!((closed(r), closed(other.path())), (1, 1));
}

#[test]
fn scenario_retire_08_a_refused_batch_leaves_no_lock_file_and_no_line_in_gits_exclude_file() {
    let dir = surface();
    let r = dir.path();
    let lock = r.join(".canon/repo-write.lock");
    let exclude = r.join(".git/info/exclude");
    std::fs::remove_file(&lock).expect("the writes of the fixture made the lock file");
    let without: String = std::fs::read_to_string(&exclude)
        .unwrap()
        .lines()
        .filter(|line| !line.contains("repo-write.lock"))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(&exclude, &without).unwrap();

    let (exit, body) = retire_batch(
        r,
        &[
            retirement(None, "demo.new.01", "gone"),
            retirement(None, "demo.new.09", "gone"),
        ],
    );
    assert_eq!(exit, Some(2), "{body}");
    assert!(!lock.exists(), "the refused batch left its lock file");
    assert_eq!(std::fs::read_to_string(&exclude).unwrap(), without);
}
