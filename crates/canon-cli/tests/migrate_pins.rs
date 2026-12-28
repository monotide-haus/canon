//! `canon migrate`'s review pinning (0.23 D6) through the real binary in a
//! real git repo. A review written before 0.15 carries no `pins`, only
//! `pin`, the commit it reviewed; one written in 0.15–0.22 pins evidence
//! record files. The gate has one freshness rule (what the evidence says),
//! so neither kind counts until `canon migrate` rewrites it: a review it can
//! show is still current becomes a current 0.23 review, every other one is
//! left as it is and listed, and a clone that lacks the history to check one
//! is refused. The clone cases run on real `git clone`s.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::RecordKind;
use serde_json::Value;

const FEATURE: &str = ".canon/specs/kind=feature/area=cart/add.feature";
const MOVED: &str = ".canon/specs/kind=feature/area=cart/basket.feature";
const REVIEW_POLICY: &str = "lint:\n  rules:\n    review-missing: { level: error, options: { scope: all } }\n    open-blocker: { level: error, options: { scope: all } }\n    blocker-unverified: { level: error, options: { scope: all } }\n";

const BASE: &str = r#"Feature: cart add
  # canon: {"schema":1,"at":"2026-10-09T00:00:00Z","actor":{"agent_id":"canon"}}

  Background:
    Given an empty cart

  # canon: {"schema":1,"at":"2026-10-09T00:00:00Z","actor":{"agent_id":"canon"}}
  @subject:cart
  @cart.add.01
  Scenario: Adding an item puts it in the cart
    When the shopper adds an item
    Then the cart holds that item

  # canon: {"schema":1,"at":"2026-10-09T00:00:00Z","actor":{"agent_id":"canon"}}
  @subject:cart
  @cart.add.02
  Scenario: Adding the same item twice counts it twice
    When the shopper adds an item twice
    Then the cart holds two of that item
"#;

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .env("CANON_ACTOR", "canon")
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> String {
    let out = canon(repo, args);
    assert!(out.status.success(), "canon {args:?}: {}", text(&out));
    text(&out)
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
        .expect("git must be on PATH");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// Write `path` and commit the spec tree; the new commit's sha.
fn commit_file(repo: &Path, path: &str, body: &str, message: &str) -> String {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, body).unwrap();
    git(repo, &["add", "-A", ".canon/specs"]);
    git(repo, &["commit", "-q", "-m", message]);
    git(repo, &["rev-parse", "HEAD"])
}

/// The gate's stdout and stderr, asserting its exit code.
fn gate(repo: &Path, exit: i32) -> String {
    let out = canon(repo, &["gate", "check"]);
    assert_eq!(out.status.code(), Some(exit), "{}", text(&out));
    text(&out)
}

fn attest(repo: &Path, id: &str) {
    ok(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            id,
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
        ],
    );
    ok(repo, &["gate", "promote"]);
}

/// A review written before 0.15, as one sits in the ledger: no `pins`, no
/// `outcome`, only the commit it reviewed. Written now, so after every
/// evidence record already in the ledger.
fn plant_legacy_review(repo: &Path, id: &str, pin: &str) {
    plant_legacy_review_by(repo, id, "reviewer-2", pin);
}

fn plant_legacy_review_by(repo: &Path, id: &str, reviewer: &str, pin: &str) {
    write_review(
        repo,
        serde_json::json!({
            "schema": 3,
            "kind": "review",
            "at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
            "actor": {"agent_id": reviewer, "role": "reviewer"},
            "authority": "unapproved-policy",
            "activity": "scenario-review",
            "project_id": "root",
            "scenario_id": id,
            "reviewer": reviewer,
            "pin": pin,
            "provenance_ref": {"upstream_ref": "docs/plan.md#review"},
        }),
    );
}

/// File `review` in the ledger, sealed with its digest.
fn write_review(repo: &Path, mut review: serde_json::Value) {
    review.as_object_mut().unwrap().remove("digest");
    let digest = canon_model::jcs::record_jcs_digest(&review).unwrap();
    review["digest"] = serde_json::json!(digest);
    let relative =
        canon_store::partition::expected_relative_path(RecordKind::Review, &review).unwrap();
    let path = repo.join(".canon/ledger").join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, serde_json::to_vec_pretty(&review).unwrap()).unwrap();
}

/// Rewrite the ledger's evidence as a canon before 0.68 wrote it: with no
/// digest of the steps it is of. Such evidence is never compared with the
/// scenario's text, so the review alone says that the text changed.
fn as_evidence_before_068(repo: &Path) {
    let ledger = repo.join(".canon/ledger");
    for (path, bytes) in files(&ledger.join("kind=evidence")) {
        let records: Vec<Value> = String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| {
                let mut record: Value = serde_json::from_str(line).unwrap();
                let fields = record.as_object_mut().unwrap();
                fields
                    .remove("steps_digest")
                    .expect("this canon records the digest of the steps");
                fields.remove("digest");
                let digest = canon_model::jcs::record_jcs_digest(&record).unwrap();
                record["digest"] = serde_json::json!(digest);
                record
            })
            .collect();
        let (relative, bytes) = canon_store::evidence_files::file_of(&records).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::write(ledger.join(relative), bytes).unwrap();
    }
}

/// A git repo with `require_review` over every scenario: `BASE` committed
/// (the returned sha), both scenarios attested by `impl-agent` with a canon
/// before 0.68, and both reviewed by `reviewer-2` before review pinning,
/// pinned to that commit.
fn legacy_repo() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(repo, REVIEW_POLICY);
    let pin = commit_file(repo, FEATURE, BASE, "cart add");
    ok(repo, &["inventory", "sync"]);
    for id in ["cart.add.01", "cart.add.02"] {
        attest(repo, id);
        plant_legacy_review(repo, id, &pin);
    }
    as_evidence_before_068(repo);
    (dir, pin)
}

/// The reviews of `scenario` in the ledger.
fn reviews_of(repo: &Path, scenario: &str) -> Vec<serde_json::Value> {
    walk(&repo.join(".canon/ledger/kind=review"))
        .into_iter()
        .map(|p| serde_json::from_slice::<serde_json::Value>(&std::fs::read(p).unwrap()).unwrap())
        .filter(|r| r["scenario_id"] == scenario)
        .collect()
}

/// Every file under `dir`, recursively.
fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}

fn commit_ledger(repo: &Path) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", "ledger"]);
}

/// Preview, then commit that plan.
fn apply_plan(repo: &Path) -> String {
    let digest = plan_digest(repo);
    // The plan after the reviews are done is the policy's, which a person approves (0.73).
    let approver = ["--approver", "owner"];
    let commit = ["migrate", "--commit", "--plan-digest", &digest];
    ok(repo, &[&commit[..], &approver].concat())
}

fn plan_digest(repo: &Path) -> String {
    ok(repo, &["migrate"])
        .lines()
        .find_map(|line| line.strip_prefix("planDigest "))
        .and_then(|rest| rest.split(';').next())
        .expect("a preview prints its planDigest")
        .to_string()
}

fn migrate(repo: &Path) -> String {
    commit_ledger(repo);
    let out = apply_plan(repo);
    commit_ledger(repo);
    out
}

/// `reviews scenario` of `id` by `reviewer`, with `extra` arguments.
fn review(repo: &Path, id: &str, reviewer: &str, extra: &[&str]) {
    let mut args = vec![
        "reviews",
        "scenario",
        id,
        "--project",
        "root",
        "--upstream-ref",
        "docs/plan.md#re-review",
        "--actor",
        reviewer,
        "--role",
        "reviewer",
        "--session",
        "sess-review",
    ];
    args.extend_from_slice(extra);
    ok(repo, &args);
}

/// Every review file of the ledger with its bytes.
fn review_files(repo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    files(&repo.join(".canon/ledger/kind=review"))
}

fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    walk(dir)
        .into_iter()
        .map(|path| {
            let bytes = std::fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}

/// The preview's `data.leftReviews`, ordered by scenario and reviewer.
fn left_reviews(repo: &Path) -> Vec<Value> {
    let out = canon(repo, &["migrate", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let preview: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut left = preview["data"]["leftReviews"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    left.sort_by_key(|r| (r["scenarioId"].to_string(), r["reviewer"].to_string()));
    left
}

/// `(scenario, reason)` of each listed review.
fn reasons(left: &[Value]) -> Vec<(&str, &str)> {
    left.iter()
        .map(|r| {
            (
                r["scenarioId"].as_str().unwrap(),
                r["reason"].as_str().unwrap(),
            )
        })
        .collect()
}

/// Run `args`, which is refused for missing history with no file changed; the
/// refusal's error object.
fn refused_for_history(repo: &Path, args: &[&str]) -> Value {
    let records = || {
        let mut records = files(&repo.join(".canon/ledger"));
        records.insert(
            repo.join("canon.yaml"),
            std::fs::read(repo.join("canon.yaml")).unwrap(),
        );
        records
    };
    let before = records();
    let out = canon(repo, args);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["error"]["code"], "MIGRATION_CONFLICT", "{answer}");
    assert_eq!(answer["error"]["reason"], "HISTORY_MISSING", "{answer}");
    assert_eq!(records(), before, "a refusal changes no file");
    assert_eq!(
        git(repo, &["status", "--porcelain"]),
        "",
        "a refusal changes no file"
    );
    answer["error"].clone()
}

/// The git commands a refusal names, in order.
fn named_commands(error: &Value) -> Vec<&str> {
    error["message"]
        .as_str()
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .collect()
}

/// The arguments of a named `git …` command, unquoted as a shell would.
fn git_args(command: &str) -> Vec<&str> {
    command
        .split_whitespace()
        .skip(1)
        .map(|word| word.trim_matches('\''))
        .collect()
}

/// gate.check.110: a pre-0.15 review does not count before `canon migrate`,
/// and the gate says `canon migrate` rewrites it only if it can show it is
/// still current; for reviews of unchanged scenarios it can, so after it both
/// are current 0.23 reviews, pinned to what the evidence says, and the gate is
/// clean.
#[test]
fn gate_check_110_a_current_old_review_is_led_to_migrate_which_pins_it() {
    let (dir, _) = legacy_repo();
    let repo = dir.path();
    let before = gate(repo, 1);
    assert!(
        before.contains("unreviewed-promotion")
            && before.contains(
                "`canon migrate` rewrites it only if it can show the review is still current"
            ),
        "{before}"
    );

    migrate(repo);
    for id in ["cart.add.01", "cart.add.02"] {
        let review = &reviews_of(repo, id)[0];
        assert!(review["pins"]["checks"].is_array(), "{review}");
        assert_eq!(
            review["pins"]["checks"][0]["verification"], "faithful",
            "{review}"
        );
        assert_eq!(
            review["reviewer"], "reviewer-2",
            "the converted review keeps its reviewer: {review}"
        );
        assert!(
            review["pins"].get("evidence").is_none(),
            "no record ids any more: {review}"
        );
    }
    gate(repo, 0);
    let converted = reviews_of(repo, "cart.add.01");
    migrate(repo);
    assert_eq!(
        reviews_of(repo, "cart.add.01"),
        converted,
        "a second run finds nothing to convert"
    );
}

/// migrate.pins.02: an edit that leaves the scenario's meaning alone keeps a
/// legacy review current through the migration; a scenario whose steps
/// changed after the pin stays stale, and `canon review add` makes it
/// current again.
#[test]
fn migrate_pins_02_a_legacy_review_of_a_changed_scenario_stays_stale() {
    let (dir, pin) = legacy_repo();
    let repo = dir.path();
    commit_file(
        repo,
        FEATURE,
        &BASE.replace(
            "Then the cart holds two of that item",
            "Then the cart holds one line with quantity two",
        ),
        "edit cart.add.02",
    );
    ok(repo, &["inventory", "sync"]);

    migrate(repo);
    assert!(
        reviews_of(repo, "cart.add.01")[0]["pins"]["checks"].is_array(),
        "the sibling is converted"
    );
    let stale = &reviews_of(repo, "cart.add.02")[0];
    assert!(
        stale.get("pins").is_none(),
        "a stale review is left as it was: {stale}"
    );
    assert_eq!(stale["pin"], pin.as_str());

    let out = gate(repo, 1);
    assert!(
        out.contains("unreviewed-promotion cart.add.02")
            && !out.contains("unreviewed-promotion cart.add.01"),
        "{out}"
    );

    review(repo, "cart.add.02", "reviewer-2", &[]);
    gate(repo, 0);
}

/// migrate.pins.03: a pre-0.15 review older than its scenario's declared
/// evidence is stale and stays stale through the migration.
#[test]
fn migrate_pins_03_a_legacy_review_older_than_the_evidence_stays_stale() {
    let (dir, _) = legacy_repo();
    let repo = dir.path();
    attest(repo, "cart.add.01");
    migrate(repo);
    assert!(reviews_of(repo, "cart.add.01")[0].get("pins").is_none());
    let out = gate(repo, 1);
    assert!(out.contains("unreviewed-promotion cart.add.01"), "{out}");
}

/// gate.check.93: a pin this repository does not have, a commit that predates
/// the scenario and a pin that is no commit id cannot be checked: each review
/// is left as it is, listed, and does not count.
#[test]
fn gate_check_93_a_review_that_cannot_be_checked_is_left_and_listed() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(repo, REVIEW_POLICY);
    let before = commit_file(
        repo,
        ".canon/specs/README.md",
        "specs land here\n",
        "before the scenarios",
    );
    commit_file(repo, FEATURE, BASE, "cart add");
    ok(repo, &["inventory", "sync"]);
    attest(repo, "cart.add.01");
    attest(repo, "cart.add.02");
    plant_legacy_review(repo, "cart.add.01", GONE);
    plant_legacy_review(repo, "cart.add.02", &before);
    plant_legacy_review_by(repo, "cart.add.02", "reviewer-4", "main");
    commit_ledger(repo);
    let reviews = review_files(repo);

    let left = left_reviews(repo);
    assert_eq!(
        reasons(&left),
        [
            ("cart.add.01", "cannot-check"),
            ("cart.add.02", "cannot-check"),
            ("cart.add.02", "cannot-check"),
        ]
    );
    let detail = |at: usize| left[at]["detail"].as_str().unwrap();
    assert!(
        detail(0).contains(&format!("commit {GONE} is not in this repository")),
        "{left:?}"
    );
    assert!(
        detail(1).contains(&format!(
            "no feature file at commit {before} holds the scenario"
        )),
        "{left:?}"
    );
    assert!(detail(2).contains("names no commit id"), "{left:?}");

    let done = migrate(repo);
    assert!(done.contains("left 3 old review(s)"), "{done}");
    assert_eq!(review_files(repo), reviews, "none is rewritten");
    let out = gate(repo, 1);
    assert!(
        out.contains("unreviewed-promotion cart.add.01")
            && out.contains("unreviewed-promotion cart.add.02"),
        "{out}"
    );
}

/// migrate.pins.05: a scenario that lived in another `.feature` file at the
/// pinned commit is found there, so moving it between files does not strand
/// its legacy review.
#[test]
fn migrate_pins_05_a_legacy_review_finds_its_scenario_in_the_file_it_lived_in() {
    let (dir, _) = legacy_repo();
    let repo = dir.path();
    std::fs::remove_file(repo.join(FEATURE)).unwrap();
    commit_file(
        repo,
        MOVED,
        &BASE.replace("Feature: cart add", "Feature: cart basket"),
        "move the cart scenarios",
    );
    ok(repo, &["inventory", "sync"]);
    migrate(repo);
    for id in ["cart.add.01", "cart.add.02"] {
        assert!(
            reviews_of(repo, id)[0]["pins"]["checks"].is_array(),
            "converted: {id}"
        );
    }
    gate(repo, 0);
}

/// migrate.pins.06: a 0.15-0.22 review pins the evidence record files it
/// saw. When the latest evidence per role is still that file the review is
/// converted faithfully (same reviewer, session and outcome, the verdict
/// and checks the evidence says); when newer evidence exists it stays stale.
#[test]
fn migrate_pins_06_a_record_pinned_review_converts_when_its_evidence_is_still_the_latest() {
    let (dir, _) = legacy_repo();
    let repo = dir.path();
    // Replace the planted pre-0.15 reviews by 0.15-0.22 ones: a `pins` block naming the evidence files.
    std::fs::remove_dir_all(repo.join(".canon/ledger/kind=review")).unwrap();
    let scenario_digest = |id: &str| {
        let file = walk(&repo.join(".canon/ledger/kind=scenario"))
            .into_iter()
            .map(|p| {
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(p).unwrap()).unwrap()
            })
            .find(|r| r["scenario_id"] == id)
            .unwrap();
        file["scenario_digest"].clone()
    };
    let evidence_pin = |id: &str| {
        // The pin names the evidence the way 0.15-0.22 wrote it: the 0.29 key and 12-hex digest of the record.
        let path = walk(&repo.join(".canon/ledger/kind=evidence"))
            .into_iter()
            .find(|p| std::fs::read_to_string(p).unwrap().contains(id))
            .unwrap();
        let record: canon_model::EvidenceRecord =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let body = serde_json::to_value(&record).unwrap();
        serde_json::json!({"key": canon_cli::migrate_names::v029::evidence_key(&body), "digest": canon_cli::migrate_names::v029::typed_digest12(&record)})
    };
    for id in ["cart.add.01", "cart.add.02"] {
        let mut review = serde_json::json!({
            "schema": 3,
            "kind": "review",
            "at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
            "actor": {"agent_id": "reviewer-2", "role": "reviewer", "session_id": "sess-review"},
            "authority": "unapproved-policy",
            "activity": "scenario-review",
            "project_id": "root",
            "scenario_id": id,
            "reviewer": "reviewer-2",
            "pin": "p1",
            "provenance_ref": {"upstream_ref": "docs/plan.md#review"},
            "pins": {"scenario_digest": scenario_digest(id), "scenario_digest_scope": "scenario", "evidence": [evidence_pin(id)]},
        });
        let digest = canon_model::jcs::record_jcs_digest(&review).unwrap();
        review["digest"] = serde_json::json!(digest);
        let path = repo.join(".canon/ledger").join(
            canon_store::partition::expected_relative_path(RecordKind::Review, &review).unwrap(),
        );
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_vec_pretty(&review).unwrap()).unwrap();
    }
    gate(repo, 1);

    // A newer evidence record for cart.add.02 makes its review stale under the old rule.
    attest(repo, "cart.add.02");
    migrate(repo);
    let converted = &reviews_of(repo, "cart.add.01")[0];
    assert_eq!(
        converted["actor"]["session_id"], "sess-review",
        "{converted}"
    );
    assert_eq!(
        converted["pins"]["checks"][0]["verification"], "faithful",
        "{converted}"
    );
    assert!(converted["pins"].get("evidence").is_none(), "{converted}");
    assert!(
        reviews_of(repo, "cart.add.02")[0]["pins"]
            .get("checks")
            .is_none(),
        "the stale review keeps its old pin"
    );
}

/// gate.check.96: a spec root `canon migrate` moved (`specs` →
/// `.canon/specs`, `former_roots: [specs]`) is searched at its old path at a
/// pin from before the move, and only for its own project: another root
/// declaring the same scenario id with the same text never answers for it.
/// Project `a`'s review is pinned as current from its former root; project
/// `b`'s, pinned to a commit before `b` existed, cannot be checked although
/// `a`'s identical scenario sat in the repo then.
#[test]
fn gate_check_96_a_moved_root_is_searched_at_its_former_path_and_only_for_its_own_project() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(repo, REVIEW_POLICY);
    let yaml = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    let roots = "    - id: root\n      root: .canon/specs\n";
    assert!(yaml.contains(roots), "{yaml}");
    std::fs::write(
        repo.join("canon.yaml"),
        yaml.replace(roots, "    - id: a\n      root: specs\n"),
    )
    .unwrap();
    let old = "specs/kind=feature/area=cart/add.feature";
    std::fs::create_dir_all(repo.join(old).parent().unwrap()).unwrap();
    std::fs::write(repo.join(old), BASE).unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "project a at specs"]);
    let pin = git(repo, &["rev-parse", "HEAD"]);

    std::fs::create_dir_all(repo.join(".canon/specs")).unwrap();
    git(
        repo,
        &["mv", "specs/kind=feature", ".canon/specs/kind=feature"],
    );
    std::fs::write(
        repo.join("canon.yaml"),
        yaml.replace(roots, "    - id: a\n      root: .canon/specs\n      former_roots: [specs]\n    - id: b\n      root: b/specs\n"),
    )
    .unwrap();
    commit_file(repo, &format!("b/{old}"), BASE, "project b");
    for project in ["a", "b"] {
        ok(
            repo,
            &[
                "evidence",
                "add",
                "--scenario",
                "cart.add.01",
                "--project",
                project,
                "--class",
                "test-run",
                "--ref",
                "npm test",
                "--role",
                "implementer",
                "--actor",
                "impl-agent",
            ],
        );
        let mut legacy = serde_json::json!({
            "schema": 3,
            "kind": "review",
            "at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
            "actor": {"agent_id": "reviewer-2", "role": "reviewer"},
            "authority": "unapproved-policy",
            "activity": "scenario-review",
            "project_id": project,
            "scenario_id": "cart.add.01",
            "reviewer": "reviewer-2",
            "pin": pin,
            "provenance_ref": {"upstream_ref": "docs/plan.md#review"},
        });
        let digest = canon_model::jcs::record_jcs_digest(&legacy).unwrap();
        legacy["digest"] = serde_json::json!(digest);
        let path = repo.join(".canon/ledger").join(
            canon_store::partition::expected_relative_path(RecordKind::Review, &legacy).unwrap(),
        );
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();
    }
    migrate(repo);
    let pinned: Vec<Value> = reviews_of(repo, "cart.add.01")
        .into_iter()
        .filter(|r| r["pins"]["checks"].is_array())
        .map(|r| r["project_id"].clone())
        .collect();
    assert_eq!(pinned, ["a"], "a is current at its former root");
    let left = left_reviews(repo);
    assert_eq!(reasons(&left), [("cart.add.01", "cannot-check")]);
    assert_eq!(left[0]["projectId"], "b", "{left:?}");
    assert!(
        left[0]["detail"]
            .as_str()
            .unwrap()
            .contains("no feature file"),
        "{left:?}"
    );
}

/// migrate.pins.08: the preview lists every review record the commit rewrites,
/// also when the scenario index is not built yet (it is derived and ignored by
/// git, so a fresh clone has none): each rewritten record is one effect naming
/// the file it replaces and the file that takes its place, and after the commit
/// the ledger changed in exactly those files.
#[test]
fn migrate_pins_08_the_preview_lists_every_review_record_it_rewrites() {
    let (dir, _) = legacy_repo();
    let repo = dir.path();
    std::fs::remove_dir_all(repo.join(".canon/ledger/kind=scenario")).unwrap();
    commit_ledger(repo);
    let reviews = |repo: &Path| -> std::collections::BTreeSet<String> {
        walk(&repo.join(".canon/ledger/kind=review"))
            .into_iter()
            .map(|p| p.strip_prefix(repo).unwrap().display().to_string())
            .collect()
    };
    let before = reviews(repo);
    assert_eq!(before.len(), 2);

    let out = canon(repo, &["migrate", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let preview: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(reviews(repo), before, "a preview writes nothing");
    let effects = preview["data"]["effects"].as_array().unwrap();
    let rewrites: Vec<&serde_json::Value> = effects
        .iter()
        .filter(|e| {
            e["action"] == "rewrite"
                && e["path"]
                    .as_str()
                    .is_some_and(|p| p.contains("kind=review"))
        })
        .collect();
    assert_eq!(
        rewrites.len(),
        2,
        "one effect per review record: {effects:?}"
    );
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();

    let done = canon(
        repo,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    );
    assert!(done.status.success(), "{}", text(&done));
    let after = reviews(repo);
    let listed_from: std::collections::BTreeSet<String> = rewrites
        .iter()
        .map(|e| e["path"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        listed_from,
        before.difference(&after).cloned().collect(),
        "the files the commit removed are the ones the preview named"
    );
    for review in after.difference(&before) {
        assert!(
            rewrites.iter().any(|e| e["detail"]
                .as_str()
                .is_some_and(|d| d.contains(review.as_str()))),
            "{review} is the new file of a listed effect: {rewrites:?}"
        );
    }
}

/// A commit no repository here has.
const GONE: &str = "0123456789abcdef0123456789abcdef01234567";

/// The scenario [`source_repo`] adds to [`BASE`].
const THIRD: &str = r#"
  # canon: {"schema":1,"at":"2026-10-09T00:00:00Z","actor":{"agent_id":"canon"}}
  @subject:cart
  @cart.add.03
  Scenario: Removing an item takes it out of the cart
    When the shopper removes an item
    Then the cart no longer holds it
"#;

/// The repository the clone tests clone. `main` holds three scenarios, each
/// attested and then reviewed before review pinning. 01 and 02 were reviewed
/// at the tip of branch `reviewed`, which `main` does not contain, and `main`
/// has changed 02 since; 03's review names a commit nobody has. The ledger is
/// committed.
fn source_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(repo, REVIEW_POLICY);
    let scenarios = format!("{BASE}{THIRD}");
    commit_file(repo, FEATURE, &scenarios, "cart add");
    git(repo, &["checkout", "-q", "-b", "reviewed"]);
    let pin = commit_file(
        repo,
        ".canon/specs/README.md",
        "reviewed here\n",
        "reviewed",
    );
    git(repo, &["checkout", "-q", "main"]);
    commit_file(
        repo,
        FEATURE,
        &scenarios.replace(
            "Then the cart holds two of that item",
            "Then the cart holds one line with quantity two",
        ),
        "edit cart.add.02",
    );
    ok(repo, &["inventory", "sync"]);
    for (id, pin) in [
        ("cart.add.01", pin.as_str()),
        ("cart.add.02", pin.as_str()),
        ("cart.add.03", GONE),
    ] {
        attest(repo, id);
        plant_legacy_review(repo, id, pin);
    }
    git(repo, &["config", "uploadpack.allowFilter", "true"]);
    commit_ledger(repo);
    dir
}

/// `git clone <flags> file://<source>`, in a directory of its own.
fn clone(source: &Path, flags: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("file://{}", source.display());
    let mut args = vec!["clone", "-q"];
    args.extend_from_slice(flags);
    args.extend([url.as_str(), "clone"]);
    git(dir.path(), &args);
    let repo = dir.path().join("clone");
    (dir, repo)
}

/// authoring.migrate.26: a shallow, a one-branch and a blob-filtered clone
/// that lack the reviewed history are refused with no file changed, naming the
/// scenarios and the commands; after those commands each preview lists what a
/// full clone lists.
#[test]
fn authoring_migrate_26_a_clone_lacking_history_is_refused_until_the_named_commands_complete_it() {
    let source = source_repo();
    let (_full_dir, full) = clone(source.path(), &[]);
    let expected = left_reviews(&full);
    assert_eq!(
        reasons(&expected),
        [
            ("cart.add.02", "scenario-changed"),
            ("cart.add.03", "cannot-check")
        ]
    );
    let cases: [(&[&str], &[&str]); 3] = [
        (
            &["--depth", "1"],
            &[
                "git fetch --unshallow",
                "git remote set-branches origin '*'",
                "git fetch origin",
            ],
        ),
        (
            &["--single-branch"],
            &["git remote set-branches origin '*'", "git fetch origin"],
        ),
        (
            &["--filter=blob:none"],
            &["git fetch --refetch --no-filter origin"],
        ),
    ];
    for (flags, commands) in cases {
        let (_dir, repo) = clone(source.path(), flags);
        let error = refused_for_history(&repo, &["migrate", "--json"]);
        assert_eq!(named_commands(&error), commands, "{flags:?}");
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains("cart.add.01")
                && message.contains("cart.add.02")
                && message.contains("A fresh full clone"),
            "{flags:?}: {message}"
        );
        for command in named_commands(&error) {
            git(&repo, &git_args(command));
        }
        assert_eq!(left_reviews(&repo), expected, "{flags:?}");
    }
}

/// authoring.migrate.27: a tree-filtered clone is refused too, and the plan
/// digest of a full clone does not get a commit past the refusal.
#[test]
fn authoring_migrate_27_a_tree_filtered_clone_refuses_a_full_clones_plan_digest() {
    let source = source_repo();
    let (_full_dir, full) = clone(source.path(), &[]);
    let digest = plan_digest(&full);
    let (_dir, repo) = clone(source.path(), &["--filter=tree:0"]);
    let error = refused_for_history(&repo, &["migrate", "--json"]);
    assert_eq!(
        named_commands(&error),
        ["git fetch --refetch --no-filter origin"]
    );
    refused_for_history(
        &repo,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    );
    for command in named_commands(&error) {
        git(&repo, &git_args(command));
    }
    assert_eq!(left_reviews(&repo), left_reviews(&full));
}

/// authoring.migrate.28: with no remote, or a remote that is itself shallow,
/// nothing completes the history, and the refusal's hint gives the way
/// through: without the checkout's `.git` the run leaves the reviews unchecked.
#[test]
fn authoring_migrate_28_without_a_full_remote_the_hint_gives_a_way_through() {
    let source = source_repo();
    let (_orphan_dir, orphan) = clone(source.path(), &["--depth", "1"]);
    git(&orphan, &["remote", "remove", "origin"]);
    let (_middle_dir, middle) = clone(source.path(), &["--depth", "1"]);
    let (_nested_dir, nested) = clone(&middle, &[]);
    for repo in [&orphan, &nested] {
        let error = refused_for_history(repo, &["migrate", "--json"]);
        let hint = error["hint"]["text"].as_str().unwrap();
        assert!(
            hint.contains("move the checkout's `.git` out of the checkout"),
            "{hint}"
        );
        // The named commands cannot help: they fail, or leave the clone shallow.
        for command in named_commands(&error) {
            Command::new("git")
                .args(git_args(command))
                .current_dir(repo)
                .output()
                .expect("git must be on PATH");
        }
        refused_for_history(repo, &["migrate", "--json"]);
        let reviews = review_files(repo);

        let aside = tempfile::tempdir().unwrap();
        std::fs::rename(repo.join(".git"), aside.path().join("git")).unwrap();
        assert_eq!(
            reasons(&left_reviews(repo)),
            [
                ("cart.add.01", "cannot-check"),
                ("cart.add.02", "cannot-check"),
                ("cart.add.03", "cannot-check")
            ]
        );
        apply_plan(repo);
        std::fs::rename(aside.path().join("git"), repo.join(".git")).unwrap();

        assert_eq!(review_files(repo), reviews, "none is rewritten");
        let out = gate(repo, 1);
        assert!(out.contains("unreviewed-promotion cart.add.01"), "{out}");
    }
}

/// authoring.migrate.29: in a full clone only the unchanged old review is
/// pinned. The preview, as text and JSON, lists every other one with scenario,
/// reviewer, time and reason; the commit leaves those as they are, and a later
/// run judges them again.
#[test]
fn authoring_migrate_29_a_full_clone_pins_only_the_unchanged_review_and_lists_the_rest() {
    let source = source_repo();
    let (_dir, repo) = clone(source.path(), &[]);
    let kept = [
        reviews_of(&repo, "cart.add.02"),
        reviews_of(&repo, "cart.add.03"),
    ];
    let listed = left_reviews(&repo);
    assert_eq!(
        reasons(&listed),
        [
            ("cart.add.02", "scenario-changed"),
            ("cart.add.03", "cannot-check")
        ]
    );
    for (listed, review) in listed.iter().zip(&kept) {
        assert_eq!(listed["projectId"], "root", "{listed}");
        assert_eq!(listed["reviewer"], "reviewer-2", "{listed}");
        assert_eq!(listed["at"], review[0]["at"], "{listed}");
    }

    let preview = ok(&repo, &["migrate"]);
    let fetch = format!("`git fetch <remote> {GONE}`");
    for said in [
        "would leave 2 old review(s) as they are",
        "cart.add.02 (project root), reviewed by reviewer-2 at ",
        ": scenario changed: ",
        "cart.add.03 (project root), reviewed by reviewer-2 at ",
        ": cannot check: commit ",
        fetch.as_str(),
    ] {
        assert!(preview.contains(said), "{said}: {preview}");
    }

    let done = migrate(&repo);
    assert!(done.contains("left 2 old review(s)"), "{done}");
    assert!(reviews_of(&repo, "cart.add.01")[0]["pins"]["checks"].is_array());
    assert_eq!(
        [
            reviews_of(&repo, "cart.add.02"),
            reviews_of(&repo, "cart.add.03")
        ],
        kept
    );
    let out = gate(&repo, 1);
    assert!(
        out.contains("unreviewed-promotion cart.add.02")
            && out.contains("unreviewed-promotion cart.add.03")
            && !out.contains("unreviewed-promotion cart.add.01"),
        "{out}"
    );
    assert_eq!(left_reviews(&repo), listed, "judged again");
}

/// authoring.migrate.30: history that decides nothing is not asked for. A
/// shallow clone is not refused when it holds every reviewed commit it must
/// read, when newer evidence settles the answer, or when another review of the
/// scenario is current.
#[test]
fn authoring_migrate_30_a_shallow_clone_is_not_refused_for_history_that_decides_nothing() {
    let source = source_repo();
    let repo = source.path();
    // Newer evidence settles 03 without its commit.
    attest(repo, "cart.add.03");
    commit_ledger(repo);
    let (_tips_dir, tips) = clone(repo, &["--depth", "1", "--no-single-branch"]);
    assert_eq!(
        reasons(&left_reviews(&tips)),
        [
            ("cart.add.02", "scenario-changed"),
            ("cart.add.03", "newer-evidence")
        ]
    );
    // Another reviewer's current reviews: the old ones are owed nothing.
    for id in ["cart.add.01", "cart.add.02", "cart.add.03"] {
        review(repo, id, "reviewer-3", &[]);
    }
    commit_ledger(repo);
    let (_tip_dir, tip) = clone(repo, &["--depth", "1"]);
    assert_eq!(
        reasons(&left_reviews(&tip)),
        [
            ("cart.add.01", "cannot-check"),
            ("cart.add.02", "cannot-check"),
            ("cart.add.03", "newer-evidence")
        ]
    );
}

/// What a canon before this one wrote where it could not check: the old review
/// of `id` carrying the pins a review made now carries.
fn pin_as_it_stands(repo: &Path, id: &str) {
    review(repo, id, "reviewer-9", &[]);
    let (mut old, mut new) = (None, None);
    for (path, bytes) in review_files(repo) {
        let record: Value = serde_json::from_slice(&bytes).unwrap();
        if record["scenario_id"] != id {
            continue;
        }
        if record["reviewer"] == "reviewer-9" {
            new = Some((path, record));
        } else {
            old = Some((path, record));
        }
    }
    let ((old_path, mut old), (new_path, new)) = (old.unwrap(), new.unwrap());
    old["pins"] = new["pins"].clone();
    std::fs::remove_file(new_path).unwrap();
    std::fs::remove_file(old_path).unwrap();
    write_review(repo, old);
}

/// authoring.migrate.31: a repository already migrated finds a wrongly pinned
/// review by previewing at the commit before the one that rewrote the reviews,
/// and a new review by the same reviewer takes its place.
#[test]
fn authoring_migrate_31_the_commit_before_a_migration_lists_a_wrongly_pinned_review() {
    let source = source_repo();
    let repo = source.path();
    let before = git(repo, &["rev-parse", "HEAD"]);
    migrate(repo);
    pin_as_it_stands(repo, "cart.add.02");
    commit_ledger(repo);
    let out = gate(repo, 1);
    assert!(
        !out.contains("unreviewed-promotion cart.add.02"),
        "the wrong pin counts: {out}"
    );

    let aside = tempfile::tempdir().unwrap();
    let old = aside.path().join("before");
    add_worktree(repo, &old, &before);
    let left = left_reviews(&old);
    assert!(
        reasons(&left).contains(&("cart.add.02", "scenario-changed")),
        "{left:?}"
    );
    // The latest review of the same reviewer is the one the gate judges.
    review(
        repo,
        "cart.add.02",
        "reviewer-2",
        &["--review-outcome", "indeterminate"],
    );
    let out = gate(repo, 1);
    assert!(out.contains("unreviewed-promotion cart.add.02"), "{out}");
}

/// Add a worktree of `repo` at `commit` at `path`.
fn add_worktree(repo: &Path, path: &Path, commit: &str) {
    let path = path.to_str().unwrap();
    git(repo, &["worktree", "add", "-q", "--detach", path, commit]);
}

/// authoring.migrate.32: in a clone lacking the reviewed history, the preview
/// at the commit before the migration refuses instead of answering.
#[test]
fn authoring_migrate_32_an_incomplete_clones_preview_of_the_old_commit_is_refused() {
    let source = source_repo();
    let before = git(source.path(), &["rev-parse", "HEAD"]);
    migrate(source.path());
    let (_partial_dir, partial) = clone(source.path(), &["--filter=blob:none"]);
    let aside = tempfile::tempdir().unwrap();
    let old = aside.path().join("before");
    add_worktree(&partial, &old, &before);
    refused_for_history(&old, &["migrate", "--json"]);
}
