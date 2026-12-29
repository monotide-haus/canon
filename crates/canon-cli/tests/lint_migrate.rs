//! `canon migrate` moving the old keys of a policy into its `lint` section, and `canon init` writing that section, through
//! the built `canon` binary.

#[path = "support/lint_repo.rs"]
mod lint_repo;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Output;

use canon_model::paths::{POLICY_APPROVAL_FILE, POLICY_FILE};
use canon_model::{EvidenceVerdict, FindingSeverity, SpecDigest};
use canon_store::tier::Tier;
use lint_repo::{
    commit, copy_dir, drop_evidence, evidence, ledger, plant_evidence, plant_finding, replace,
    write, BY, CHANGE, FEATURE, PAID,
};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;

/// Every old key, each asking for something else than its default.
const EVERY_KEY: &str = "\
# the owner's rules
trust_required: {}
reviews: # rounds
  max_rounds: 1
  since: 2026-01-01T00:00:00Z
staleness:
  # a day of commits
  mode: require
  max_commits_behind: 5
  surface_scoped: false
test_targets:
  mode: require
spec_coverage:
  require_evidence: true
  exclude_lanes: [process]
  require_cases: [failure, edge] # no golden path alone
  require_review:
    scope: []
  require_audit: { rate: 1, seed: conformance, scope: [] }
  require_ci_run: { scope: [], min_cases: 1 }
  require_proof: { scope: [building, verifying, shipped] }
  disallow_unowned: true
  disallow_dangling_references: true
experimental:
  evidence_binding: { mode: require, strength: report }
";

const OLD_KEYS: [&str; 5] = [
    "reviews",
    "staleness",
    "test_targets",
    "spec_coverage",
    "experimental",
];

fn run(repo: &Path, args: &[&str], environment: &[(&str, &str)]) -> Output {
    let mut command = lint_repo::hermetic::canon();
    command
        .args(args)
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .env_remove("CANON_ACTOR")
        .envs(environment.iter().copied());
    command.output().expect("spawn canon binary")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The answer of `canon <args> --json` in a person's shell.
fn answer(repo: &Path, args: &[&str]) -> Value {
    json_of(&run(repo, &[args, &["--json"]].concat(), &[]))
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(out)))
}

/// A new repository with `policy`.
fn repo_with(policy: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let init = run(dir.path(), &["init", "--no-harness", "--no-agents-md"], &[]);
    assert!(init.status.success(), "{}", text(&init));
    write_policy(dir.path(), policy);
    dir
}

fn write_policy(repo: &Path, policy: &str) {
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    std::fs::write(repo.join(POLICY_FILE), policy).unwrap();
}

fn policy(repo: &Path) -> String {
    std::fs::read_to_string(repo.join(POLICY_FILE)).unwrap()
}

fn approve(repo: &Path) {
    let out = run(repo, &["policy", "approve", "--approver", "owner"], &[]);
    assert!(out.status.success(), "{}", text(&out));
}

fn approval(repo: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(repo.join(POLICY_APPROVAL_FILE)).unwrap()).unwrap()
}

/// Every file of the repository that is not derived, with its bytes.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files(&path));
        } else if path.extension().is_none_or(|end| end != "lock") {
            out.insert(path.clone(), std::fs::read(path).unwrap());
        }
    }
    out
}

/// What the gate says: its exit status, and the subject, rule and level of each violation.
type Verdict = (Option<i32>, BTreeSet<(String, String, String)>);

fn gate(repo: &Path) -> Verdict {
    let out = run(repo, &["gate", "check", "--json"], &[]);
    let body = json_of(&out);
    let word = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let violations = body["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("{body:#}"))
        .iter()
        // The policy itself is approved by the move, which is the point of it.
        .filter(|violation| !word(&violation["message"]).contains("canon policy approve"))
        .map(|violation| {
            (
                word(&violation["subject"]),
                word(&violation["rule"]),
                word(&violation["level"]),
            )
        })
        .collect();
    (out.status.code(), violations)
}

/// Runs `canon migrate` until the plan it shows is the move of the policy: that preview.
fn preview_of_the_policy(repo: &Path) -> Value {
    for _ in 0..4 {
        let preview = answer(repo, &["migrate"]);
        assert_eq!(preview["ok"], true, "{preview:#}");
        if preview["data"]["policy"].is_object() {
            return preview;
        }
        let digest = preview["data"]["planDigest"].as_str().unwrap();
        let done = answer(repo, &["migrate", "--commit", "--plan-digest", digest]);
        assert_eq!(done["ok"], true, "{done:#}");
    }
    panic!("the policy was never planned");
}

/// Moves the policy with the approval of a person: the preview.
fn migrate(repo: &Path) -> Value {
    let preview = preview_of_the_policy(repo);
    let digest = preview["data"]["planDigest"].as_str().unwrap();
    let done = answer(
        repo,
        &[
            "migrate",
            "--commit",
            "--plan-digest",
            digest,
            "--approver",
            "owner",
        ],
    );
    assert_eq!(done["ok"], true, "{done:#}");
    let moved = policy(repo);
    for key in OLD_KEYS {
        assert!(!moved.contains(&format!("\n{key}:")), "{moved}");
    }
    preview
}

/// What the last canon that read the old keys says of the repository of `case`, recorded with that canon: canon itself no
/// longer reads them.
fn before(case: &str) -> Verdict {
    let held: BTreeMap<String, Verdict> =
        serde_json::from_str(include_str!("fixtures/lint_before.json")).unwrap();
    held.get(case).unwrap_or_else(|| panic!("{case}")).clone()
}

/// The policy as a canon before the `lint` section approved it.
fn approve_old(repo: &Path) {
    let digest = Sha256::digest(policy(repo));
    let approval = json!({
        "format": 2,
        "policy_digest": format!("sha256:{digest:x}"),
        "approved_by": "owner",
        "approved_at": LATER_STILL,
        "meaning": "approval",
        "note": null,
    });
    std::fs::write(repo.join(POLICY_APPROVAL_FILE), approval.to_string()).unwrap();
}

/// The gate once the policy is moved.
fn after(repo: &Path) -> Verdict {
    migrate(repo);
    gate(repo)
}

/// After every record of the repository.
const LATER: &str = "2026-10-12T00:00:00Z";
const LATER_STILL: &str = "2026-10-13T00:00:00Z";

/// An old policy, what breaks it in [`lint_repo::repo`], and the rule that says so.
type Broken = (&'static str, fn(&Path), &'static str);

const BROKEN: [Broken; 16] = [
    (
        "spec_coverage:\n  require_review: { scope: [], block_on_findings: false }\n",
        |_| {},
        "review-missing",
    ),
    (
        "spec_coverage:\n  require_review: { scope: [] }\n",
        |repo| {
            plant_finding(repo, (CHANGE, 1), FindingSeverity::Blocker, LATER, None);
        },
        "open-blocker",
    ),
    (
        "spec_coverage:\n  require_review: { distinct_actor: false }\n",
        |repo| {
            let fixed = Some(LATER_STILL);
            plant_finding(repo, (CHANGE, 1), FindingSeverity::Blocker, LATER, fixed);
        },
        "blocker-unverified",
    ),
    (
        "reviews: { max_rounds: 1, since: 2026-01-01 }\n",
        |repo| {
            plant_finding(repo, (CHANGE, 2), FindingSeverity::Note, LATER, None);
        },
        "review-rounds",
    ),
    (
        "spec_coverage: { require_evidence: true }\n",
        drop_evidence,
        "evidence-missing",
    ),
    (
        "spec_coverage: { require_evidence: true, scope: [verifying] }\n",
        |repo| {
            let record = evidence(PAID, EvidenceVerdict::Divergent, LATER);
            ledger(repo).write(&record).unwrap();
        },
        "evidence-divergent",
    ),
    (
        "spec_coverage: { scope: [verifying], exclude_lanes: [process] }\n",
        |repo| {
            let other = SpecDigest::parse("a".repeat(64)).unwrap();
            let record = evidence(PAID, EvidenceVerdict::Faithful, LATER);
            ledger(repo)
                .write(&record.with_steps_digest(Some(other)))
                .unwrap();
        },
        "evidence-steps",
    ),
    (
        "staleness: { max_commits_behind: { cel: \"0\" }, surface_scoped: false }\n",
        stale,
        "evidence-stale",
    ),
    (
        "test_targets: { mode: require }\n",
        lose_a_test,
        "test-missing",
    ),
    (
        "spec_coverage: { require_proof: { scope: [] } }\n",
        ask_for_live_proof,
        "proof-level",
    ),
    (
        "experimental: { evidence_binding: { mode: require, strength: artifact } }\n",
        |_| {},
        "evidence-binding",
    ),
    (
        "spec_coverage: { require_ci_run: { scope: [verifying], min_cases: 3 } }\n",
        |_| {},
        "ci-run",
    ),
    (
        "spec_coverage: { require_audit: { rate: 1, seed: s, scope: [] } }\n",
        |_| {},
        "audit-missing",
    ),
    (
        "spec_coverage: { require_cases: [edge] }\n",
        |_| {},
        "case-missing",
    ),
    (
        "spec_coverage: { disallow_unowned: true }\n",
        |repo| {
            let feature = lint_repo::read(repo, FEATURE);
            let more = format!("{feature}\n{BY}  @case:failure\n  @checkout.pay.03\n  Scenario: Nobody's\n    Given a cart\n");
            write(repo, FEATURE, &more);
        },
        "scenario-unowned",
    ),
    (
        "spec_coverage: { disallow_dangling_references: true }\n",
        |repo| {
            plant_finding(repo, ("gone", 1), FindingSeverity::Note, LATER, None);
        },
        "reference-dangling",
    ),
];

fn stale(repo: &Path) {
    let sha = commit(repo);
    plant_evidence(repo, PAID, LATER, Some(&sha));
    // One commit more than [`EVERY_KEY`] allows.
    for _ in 0..6 {
        commit(repo);
    }
}

fn lose_a_test(repo: &Path) {
    write(
        repo,
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    );
    write(
        repo,
        "src/lib.rs",
        "#[test]\nfn checkout_pay_01_pays() {}\n",
    );
    write(
        repo,
        "junit.xml",
        "<testsuites name=\"nextest-run\"><testsuite name=\"demo\"><testcase classname=\"demo\" name=\"checkout_pay_01_pays\"/></testsuite></testsuites>",
    );
    commit(repo);
    let add = [
        "evidence",
        "add",
        "--scenario",
        PAID,
        "--report",
        "junit:junit.xml",
        "--role",
        "implementer",
        "--actor",
        "impl",
        "--session",
        "s-impl",
        "--promote",
    ];
    lint_repo::ok(repo, &add);
    write(repo, "src/lib.rs", "");
}

fn ask_for_live_proof(repo: &Path) {
    let tag = format!("  @{PAID}\n");
    replace(repo, FEATURE, &tag, &format!("  @proof:live\n{tag}"));
}

/// migrate.lint.01
#[test]
fn migrate_lint_01_a_policy_of_every_old_key_gives_the_same_verdicts_after_the_move() {
    let judge = |old: &str, policy: &str, breaks: fn(&Path), rule: &str| {
        let dir = lint_repo::repo();
        let repo = dir.path();
        breaks(repo);
        write_policy(repo, policy);
        commit(repo);
        approve_old(repo);
        let after = after(repo);
        let case = format!("{rule}, {old}");
        assert_eq!(before(&case), after, "{case}");
        assert_eq!(after.0, Some(1), "{case}");
        assert!(
            after.1.iter().any(|(_, broken, _)| broken == rule),
            "{case}: {after:?}"
        );
    };
    std::thread::scope(|scope| {
        for (old, breaks, rule) in BROKEN {
            scope.spawn(move || judge("its key alone", old, breaks, rule));
            scope.spawn(move || judge("every key", EVERY_KEY, breaks, rule));
        }
    });
    // Records that break none.
    let dir = lint_repo::repo();
    write_policy(
        dir.path(),
        "reviews: { max_rounds: 3 }\nstaleness: { mode: warn }\nspec_coverage: { require_evidence: true, scope: [verifying], require_cases: [failure] }\n",
    );
    approve_old(dir.path());
    assert_eq!(before("nothing broken"), (Some(0), BTreeSet::new()));
    assert_eq!(after(dir.path()), before("nothing broken"));
}

/// migrate.lint.02: an old key left in the policy is one violation that names it and the way out; neither it nor a `lint`
/// section beside it answers anything, and an approval and a write are refused with the same way out.
#[test]
fn migrate_lint_02_an_old_key_left_in_the_policy_fails_the_gate_and_the_writes() {
    for (keys, old) in [
        ("reviews", "reviews: { max_rounds: 1 }\n"),
        ("staleness", "staleness: { mode: warn }\n"),
        ("test_targets", "test_targets: { mode: require }\n"),
        (
            "spec_coverage",
            "spec_coverage: { require_evidence: true }\n",
        ),
        (
            "experimental",
            "experimental: { evidence_binding: { mode: require } }\n",
        ),
        (
            "reviews",
            "reviews: { max_rounds: 1 }\nlint: { rules: { review-missing: error } }\n",
        ),
        (
            "reviews, staleness",
            "staleness: { mode: warn }\nreviews: { max_rounds: 1 }\n",
        ),
    ] {
        let dir = lint_repo::repo();
        let repo = dir.path();
        write_policy(repo, old);
        commit(repo);
        approve_old(repo);
        let out = run(repo, &["gate", "check", "--json"], &[]);
        assert_eq!(out.status.code(), Some(1), "{old}: {}", text(&out));
        let body = json_of(&out);
        let [violation] = body["data"]["violations"].as_array().unwrap().as_slice() else {
            panic!("{old}: {body:#}");
        };
        assert_eq!(violation["subject"], keys, "{old}: {violation}");
        let said = violation["message"].as_str().unwrap();
        assert!(said.contains("`canon migrate`"), "{old}: {said}");

        let held = files(repo);
        let round = [
            "findings",
            "create",
            "--change",
            CHANGE,
            "--round",
            "2",
            "--seq",
            "1",
            "--severity",
            "note",
            "--summary",
            "a",
            "--actor",
            "rev",
            "--session",
            "s-rev",
            "--as",
            "reviewer",
        ];
        for call in [&["policy", "approve", "--approver", "owner"][..], &round] {
            let refused = answer(repo, call);
            let error = &refused["error"];
            assert_eq!(refused["ok"], false, "{old}: {refused:#}");
            assert!(
                error["hint"].to_string().contains("canon migrate"),
                "{old}: {error}"
            );
            assert!(held == files(repo), "{old}: nothing is written");
        }
    }
}

/// A policy nobody approved is approved by its move, and what it asked for stays asked from the beginning.
#[test]
fn a_policy_nobody_approved_keeps_its_verdicts() {
    let dir = lint_repo::repo();
    let repo = dir.path();
    drop_evidence(repo);
    write_policy(repo, "spec_coverage: { require_evidence: true }\n");
    let after = after(repo);
    assert_eq!(before("never approved"), after);
    assert!(!after.1.is_empty());
}

/// migrate.lint.03, with the answer of an agent and of a person in one place: the same question as `canon policy approve`.
#[test]
fn migrate_lint_03_only_a_person_or_the_answer_of_one_moves_the_policy() {
    let dir = repo_with(EVERY_KEY);
    let repo = dir.path();
    approve_old(repo);
    let preview = preview_of_the_policy(repo);
    let digest = preview["data"]["planDigest"].as_str().unwrap();
    let before = files(repo);
    let call = ["migrate", "--commit", "--plan-digest", digest];
    let refused = |more: &[&str], environment: &[(&str, &str)]| {
        let out = run(repo, &[&call[..], more, &["--json"]].concat(), environment);
        assert_eq!(out.status.code(), Some(2), "{more:?}: {}", text(&out));
        assert!(before == files(repo), "{more:?}: nothing is written");
        json_of(&out)["error"].clone()
    };
    let agent = [("CANON_ROLE", "implementer")];

    // An agent that names a person without their answer is refused as `canon policy approve` refuses it.
    let approver = ["--approver", "owner"];
    let of_policy = json_of(&run(
        repo,
        &["policy", "approve", "--approver", "owner", "--json"],
        &agent,
    ))["error"]
        .clone();
    for more in [&[][..], &approver] {
        let error = refused(more, &agent);
        assert_eq!(error["code"], "ACTOR_DENIED", "{error}");
        assert_eq!(error["code"], of_policy["code"], "{of_policy}");
        assert_eq!(error["field"], of_policy["field"], "{of_policy}");
    }
    let relayed = [
        "--approver",
        "owner",
        "--relayed-via",
        "ask",
        "--actor",
        "agent-a",
    ];
    refused(&relayed, &agent);
    // A person says who approves, and of which plan.
    let error = refused(&[], &[]);
    assert_eq!(error["reason"], "MISSING_ARGUMENT", "{error}");
    assert_eq!(error["field"], "/approver", "{error}");
    let other = format!("sha256:{}", "0".repeat(64));
    let stale = run(
        repo,
        &[
            "migrate",
            "--commit",
            "--plan-digest",
            &other,
            "--approver",
            "owner",
            "--json",
        ],
        &[],
    );
    assert_eq!(json_of(&stale)["error"]["code"], "PLAN_STALE");
    assert!(before == files(repo), "nothing is written");

    // The person in their own shell, and an agent with their answer.
    let second = TempDir::new().unwrap();
    copy_dir(repo, second.path());
    let done = run(repo, &[&call[..], &approver].concat(), &[]);
    assert!(done.status.success(), "{}", text(&done));
    let own = approval(repo);
    assert_eq!(own["approved_by"], "owner", "{own}");
    assert!(own.get("relay").is_none_or(Value::is_null), "{own}");

    let answered = [
        &call[..],
        &relayed,
        &["--relay-ref", "GT-12", "--note", "yes, move it"],
    ]
    .concat();
    let done = run(second.path(), &answered, &agent);
    assert!(done.status.success(), "{}", text(&done));
    let relayed = approval(second.path());
    assert_eq!(relayed["approved_by"], "owner", "{relayed}");
    assert_eq!(relayed["note"], "yes, move it", "{relayed}");
    assert_eq!(relayed["relay"]["role"], "implementer", "{relayed}");
    assert_eq!(relayed["relay"]["actor"], "agent-a", "{relayed}");
    assert_eq!(policy(repo), policy(second.path()));
}

/// migrate.lint.04
#[test]
fn migrate_lint_04_the_preview_shows_both_sides_and_the_move_keeps_comments_and_the_start_of_the_cap(
) {
    let dir = repo_with(EVERY_KEY);
    let repo = dir.path();
    approve_old(repo);
    let preview = preview_of_the_policy(repo);
    let shown = &preview["data"]["policy"];
    assert_eq!(shown["oldKeys"], json!(OLD_KEYS), "{shown:#}");
    assert!(shown["lint"].as_str().unwrap().contains("\nlint:\n"));
    let rules = shown["rules"].as_array().unwrap();
    let rounds = rules
        .iter()
        .find(|rule| rule["rule"] == "review-rounds")
        .unwrap();
    let setting = json!({"level": "error", "options": {"max_rounds": 1}});
    assert_eq!(rounds["before"], setting);
    assert_eq!(rounds["after"], setting);
    assert_eq!(rounds["since"]["at"], "2026-01-01T00:00:00Z");
    assert!(rules.iter().all(|rule| rule["before"] == rule["after"]));
    let said = text(&run(repo, &["migrate"], &[]));
    for line in [
        "  exclude_lanes: [process]",
        "review-rounds: error (max_rounds: 1) -> error (max_rounds: 1), since 2026-01-01T00:00:00Z",
        "--approver \"<their name>\"",
    ] {
        assert!(said.contains(line), "missing {line:?} in:\n{said}");
    }

    migrate(repo);
    let moved = policy(repo);
    assert!(
        moved.starts_with(
            "# the owner's rules\ntrust_required: {}\n# A rule under `lint` has a level"
        ),
        "{moved}"
    );
    // The comments among the lines of an old key go with them.
    for gone in ["# rounds", "a day of commits", "no golden path alone"] {
        assert!(!moved.contains(gone), "{gone:?} is left in:\n{moved}");
    }
    let state = answer(repo, &["policy", "get"]);
    assert_eq!(state["data"]["state"], "approved", "{state:#}");
    let rules = state["data"]["rules"].as_array().unwrap();
    let since =
        |name: &str| rules.iter().find(|rule| rule["rule"] == name).unwrap()["since"].clone();
    assert_eq!(since("review-rounds")["at"], "2026-01-01T00:00:00Z");
    assert_eq!(since("evidence-stale")["kind"], "beginning");

    let before = files(repo);
    let again = answer(repo, &["migrate"]);
    assert!(again["data"]["policy"].is_null(), "{again:#}");
    assert_eq!(again["data"]["effects"], json!([]), "{again:#}");
    assert_eq!(before, files(repo));
}

/// A rule changed after the last approval holds from the approval of the move, the others from the beginning.
#[test]
fn a_policy_edited_since_its_approval_keeps_the_start_of_what_was_approved() {
    let dir = repo_with("staleness:\n  mode: warn\nreviews:\n  max_rounds: 3\n");
    let repo = dir.path();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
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
            .unwrap();
        assert!(out.status.success(), "{}", text(&out));
    };
    approve_old(repo);
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "approved"]);
    write_policy(
        repo,
        "staleness:\n  mode: warn\nreviews:\n  max_rounds: 2\n",
    );
    let preview = migrate(repo);
    let since: BTreeMap<&str, &Value> = preview["data"]["policy"]["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rule| (rule["rule"].as_str().unwrap(), &rule["since"]["kind"]))
        .collect();
    assert_eq!(since["review-rounds"], "unapproved");
    assert_eq!(since["evidence-stale"], "beginning");
    let rules = answer(repo, &["policy", "get"])["data"]["rules"].clone();
    let rounds = rules
        .as_array()
        .unwrap()
        .iter()
        .find(|rule| rule["rule"] == "review-rounds")
        .unwrap()
        .clone();
    assert_eq!(rounds["since"]["kind"], "approval", "{rounds}");
}

/// The policy and its approval are one operation: a run that stopped between them is finished, not left half done.
#[test]
fn a_move_that_stopped_after_the_policy_is_finished_with_its_approval() {
    let dir = repo_with(EVERY_KEY);
    let repo = dir.path();
    let preview = preview_of_the_policy(repo);
    let digest = preview["data"]["planDigest"].as_str().unwrap();
    let commit = [
        "migrate",
        "--commit",
        "--plan-digest",
        digest,
        "--approver",
        "owner",
    ];
    let stopped = run(
        repo,
        &commit,
        &[("CANON_TEST_FAIL_OP_AT", "after-target-0")],
    );
    assert_eq!(stopped.status.code(), Some(1), "{}", text(&stopped));
    assert!(policy(repo).contains("\nlint:\n"));
    assert!(!repo.join(POLICY_APPROVAL_FILE).exists());
    approve(repo);
    let held = approval(repo);
    let first = &held["history"][0];
    assert_eq!(first["at"], "1970-01-01T00:00:00Z", "{held}");
}

/// The next preview does not say there is nothing to move, and the commit of the plan a person approved finishes it.
#[test]
fn a_move_that_stopped_is_named_by_a_preview_and_finished_by_the_commit() {
    let dir = repo_with(EVERY_KEY);
    let repo = dir.path();
    let preview = preview_of_the_policy(repo);
    let digest = preview["data"]["planDigest"].as_str().unwrap();
    let commit = [
        "migrate",
        "--commit",
        "--plan-digest",
        digest,
        "--approver",
        "owner",
    ];
    let stopped = run(
        repo,
        &commit,
        &[("CANON_TEST_FAIL_OP_AT", "after-target-0")],
    );
    assert_eq!(stopped.status.code(), Some(1), "{}", text(&stopped));
    let halfway = files(repo);
    let named = run(repo, &["migrate"], &[]);
    assert!(text(&named).contains("a run stopped"), "{}", text(&named));
    assert_eq!(halfway, files(repo), "a preview writes nothing");
    let done = run(repo, &commit, &[]);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    assert!(text(&done).contains("finished the move"), "{}", text(&done));
    assert_eq!(approval(repo)["approved_by"], "owner");
}

/// An old key that says nothing is left beside the section all the same.
#[test]
fn an_empty_old_key_beside_the_section_is_refused_as_any_other() {
    for key in ["experimental", "staleness", "test_targets", "spec_coverage"] {
        let dir = repo_with(&format!(
            "lint:\n  rules:\n    review-missing: error\n{key}: {{}}\n"
        ));
        let out = run(dir.path(), &["migrate", "--json"], &[]);
        assert_eq!(out.status.code(), Some(2), "{key}: {}", text(&out));
        assert_eq!(json_of(&out)["error"]["code"], "CONFIG_INVALID", "{key}");
    }
}

/// A key of `staleness` written as `null` is unset, as it was before the section.
#[test]
fn a_null_below_staleness_is_unset() {
    for section in [
        "staleness: { mode: null }",
        "staleness: { max_commits_behind: null, surface_scoped: null }",
        "staleness: { mode: warn, max_commits_behind: null }",
    ] {
        let dir = repo_with(&format!("{section}\n"));
        let out = run(dir.path(), &["migrate", "--json"], &[]);
        assert_eq!(out.status.code(), Some(0), "{section}: {}", text(&out));
    }
}

/// A policy edited since an approval whose text is nowhere: the edit is not taken for what was approved.
#[test]
fn an_edit_is_not_taken_for_the_approved_text_that_is_gone() {
    let dir = repo_with("spec_coverage: { require_review: {} }\n");
    let repo = dir.path();
    let old = json!({
        "policy_digest": format!("sha256:{}", "a".repeat(64)),
        "approved_by": "owner",
        "approved_at": "2026-10-09T00:00:00Z",
        "note": null,
    });
    std::fs::write(repo.join(POLICY_APPROVAL_FILE), old.to_string()).unwrap();
    let digest = preview_of_the_policy(repo)["data"]["planDigest"].clone();
    let commit = [
        "migrate",
        "--commit",
        "--plan-digest",
        digest.as_str().unwrap(),
        "--approver",
        "owner",
    ];
    let done = run(repo, &commit, &[]);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    let held = approval(repo);
    assert_eq!(held["history"].as_array().unwrap().len(), 1, "{held}");
    assert_ne!(held["history"][0]["at"], "1970-01-01T00:00:00Z", "{held}");
}

/// On a server the step that moves the old keys is a person's too.
#[test]
fn on_a_server_status_names_the_move_as_a_persons_step() {
    let dir = repo_with(EVERY_KEY);
    let out = run(dir.path(), &["status", "--json"], &[("CANON_SERVED", "1")]);
    // a person's step is in the text alone: it is no command line of canon
    let said = json_of(&out)["meta"]["next"].clone();
    assert!(said.is_null(), "{}", text(&out));
    let shown = text(&run(dir.path(), &["status"], &[("CANON_SERVED", "1")]));
    assert!(shown.contains("canon-server migrate "), "{shown}");
}

/// migrate.lint.05
#[test]
fn migrate_lint_05_an_old_section_that_does_not_read_is_refused_and_named() {
    let broken = [
        ("reviews: { max_rounds: lots }", "max_rounds"),
        ("reviews: { max_rounds: 3, round: 1 }", "round"),
        ("reviews: { max_rounds: 3, since: yesterday }", "yesterday"),
        ("staleness: { mode: strict }", "staleness.mode"),
        ("staleness: { max_commits: 3 }", "max_commits"),
        ("test_targets: { mode: off }", "test_targets.mode"),
        (
            "spec_coverage: { require_cases: [Not-A-Case] }",
            "Not-A-Case",
        ),
        (
            "spec_coverage: { require_evidences: true }",
            "require_evidences",
        ),
        (
            "experimental: { evidence_binding: { mode: strict } }",
            "evidence_binding.mode",
        ),
        ("experimental: { evidence: 1 }", "evidence"),
    ];
    for (section, named) in broken {
        let dir = repo_with(&format!("{section}\n"));
        let repo = dir.path();
        let before = files(repo);
        for more in [
            &[][..],
            &[
                "--commit",
                "--plan-digest",
                "sha256:0",
                "--approver",
                "owner",
            ],
        ] {
            let refused = answer(repo, &[&["migrate"], more].concat());
            let error = &refused["error"];
            assert_eq!(error["code"], "CONFIG_INVALID", "{section}: {refused:#}");
            assert_eq!(error["reason"], "POLICY", "{section}: {error}");
            let message = error["message"].as_str().unwrap();
            let key = section.split(':').next().unwrap();
            assert!(message.contains(&format!("`{key}`")), "{message}");
            assert!(message.contains(named), "{message}");
            assert!(before == files(repo), "{section}: no file is changed");
        }
    }
    // Which of the two holds is not guessed either.
    let dir = repo_with("reviews: { max_rounds: 3 }\nlint: { rules: { review-rounds: off } }\n");
    let refused = answer(dir.path(), &["migrate"]);
    assert_eq!(refused["error"]["code"], "CONFIG_INVALID", "{refused:#}");
}

/// migrate.lint.06
#[test]
fn migrate_lint_06_a_scenario_of_a_missing_subject_is_caught_only_where_it_was_before() {
    let policies = [
        ("{ scope: [building], require_evidence: true }", true),
        ("{ scope: [building], require_review: {} }", true),
        ("{ scope: [building] }", false),
        ("{ require_review: {} }", false),
    ];
    for (section, caught) in policies {
        let dir = repo_with(&format!("spec_coverage: {section}\n"));
        let repo = dir.path();
        let made = run(
            repo,
            &[
                "scenarios",
                "create",
                "--id",
                "cart.add.01",
                "--title",
                "An item is added",
                "--subject",
                "no-such-subject",
            ],
            &[],
        );
        assert!(made.status.success(), "{}", text(&made));
        approve_old(repo);
        let after = after(repo);
        assert_eq!(before(&format!("missing subject, {section}")), after);
        let named = after
            .1
            .iter()
            .any(|(subject, _, _)| subject.contains("cart.add.01"));
        assert_eq!(named, caught, "{section}: {after:?}");
    }
}

/// The one verdict the move changes, which the preview says.
#[test]
fn a_scope_beside_a_warning_about_proof_is_said_to_loosen() {
    let loosens = |section: &str| {
        let dir = repo_with(&format!("spec_coverage: {section}\n"));
        let preview = preview_of_the_policy(dir.path());
        preview["data"]["policy"]["loosened"].is_string()
    };
    assert!(loosens(
        "{ scope: [building], require_proof: { mode: warn } }"
    ));
    assert!(!loosens("{ scope: [building], require_proof: {} }"));
    assert!(!loosens("{ require_proof: { mode: warn } }"));
    assert!(!loosens(
        "{ scope: [building], require_proof: { mode: warn }, require_evidence: true }"
    ));
}

/// migrate.lint.07
#[test]
fn migrate_lint_07_init_writes_the_lint_section_and_no_old_key() {
    for level in ["light", "standard", "strict"] {
        let dir = TempDir::new().unwrap();
        let repo = dir.path();
        let init = run(repo, &["init", "--policy", level], &[]);
        assert!(init.status.success(), "{}", text(&init));
        let written: serde_yaml::Value = serde_yaml::from_str(&policy(repo)).unwrap();
        let rules = &written["lint"]["rules"];
        assert_eq!(
            rules["review-rounds"]["options"]["max_rounds"], 3,
            "{level}"
        );
        assert!(OLD_KEYS.iter().all(|key| written.get(key).is_none()));
        let status = answer(repo, &["status"]);
        assert_eq!(status["data"]["policy"]["level"], level, "{status:#}");
        // The rules name the level without its line too.
        let body = policy(repo).split_once('\n').unwrap().1.to_string();
        write_policy(repo, &body);
        let status = answer(repo, &["status"]);
        assert_eq!(status["data"]["policy"]["level"], level, "{status:#}");
        approve(repo);
        let gate = answer(repo, &["gate", "check"]);
        assert_eq!(gate["data"]["violations"], json!([]), "{level}: {gate:#}");
        assert!(answer(repo, &["migrate"])["data"]["policy"].is_null());
    }
}

/// `canon migrate` as a server runs it: the policy waits and holds nothing up until the answer of a person comes with the call.
#[test]
fn on_a_server_the_policy_waits_for_the_answer_of_a_person() {
    let dir = repo_with(EVERY_KEY);
    let repo = dir.path();
    let served = [("CANON_SERVED", "1")];
    let migrate = |more: &[&str]| {
        json_of(&run(
            repo,
            &[&["migrate"], more, &["--json"]].concat(),
            &served,
        ))
    };
    let waiting = |answer: &Value| {
        answer["meta"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|warning| warning["code"] == "POLICY_MIGRATION_WAITS")
            .map(|warning| warning["message"].as_str().unwrap().to_string())
    };
    let before = files(repo);
    let preview = migrate(&[]);
    assert_eq!(preview["ok"], true, "{preview:#}");
    assert!(preview["data"]["planDigest"].is_null(), "{preview:#}");
    let said = waiting(&preview).expect("the policy waits");
    for word in [
        "review-rounds: error (max_rounds: 1)",
        "canon-server migrate --repository <owner/name> --approver <their name> --note",
        "--relayed-via <the question tool> --relay-ref <source>",
    ] {
        assert!(said.contains(word), "missing {word:?} in: {said}");
    }
    assert_eq!(before, files(repo));

    let words = ["--approver", "owner", "--note", "yes"];
    let preview = migrate(&words);
    let digest = preview["data"]["planDigest"].as_str().unwrap();
    let done = migrate(&[&["--commit", "--plan-digest", digest], &words[..]].concat());
    assert_eq!(done["ok"], true, "{done:#}");
    let held = approval(repo);
    assert_eq!(held["approved_by"], "owner", "{held}");
    assert_eq!(held["note"], "yes", "{held}");
    let after = migrate(&words);
    assert!(after["data"]["planDigest"].is_null(), "{after:#}");
    assert!(waiting(&after).is_none(), "{after:#}");

    // A section that does not read is said, and holds nothing up either.
    write_policy(repo, "staleness: { mode: strict }\n");
    let preview = migrate(&[]);
    assert_eq!(preview["ok"], true, "{preview:#}");
    assert!(waiting(&preview).unwrap().contains("staleness.mode"));
}

/// The brief of the change `login`, which says `intent`, with the `Approved:` line of `at` a canon of before 0.58 wrote for it.
fn approved_brief(intent: &str, at: &str) -> (String, String) {
    let body = format!("# Login\n\n## Intent\n\n{intent}\n");
    let digest = format!("sha256:{:x}", Sha256::digest(body.as_bytes()));
    let brief = format!("{body}\nApproved: owner {at} — \"go\" (brief {digest})\n");
    (brief, digest)
}

/// The `change_state` records of `change` in the ledger.
fn change_states_of(repo: &Path, change: &str) -> Vec<Value> {
    std::fs::read_dir(repo.join(".canon/ledger/kind=change_state"))
        .unwrap()
        .map(|entry| {
            serde_json::from_slice::<Value>(&std::fs::read(entry.unwrap().path()).unwrap()).unwrap()
        })
        .filter(|state| state["change_id"] == change)
        .collect()
}

/// A repository with old keys whose change `login` has its approval of 2026-12-09 folded into a record.
fn repo_with_a_folded_approval() -> TempDir {
    let dir = repo_with(EVERY_KEY);
    let repo = dir.path();
    write(
        repo,
        ".canon/changes/login/brief.md",
        &approved_brief("Sign in.", "2026-12-09T13:39:17Z").0,
    );
    let preview = answer(repo, &["migrate"]);
    let digest = preview["data"]["planDigest"].as_str().unwrap();
    let done = answer(repo, &["migrate", "--commit", "--plan-digest", digest]);
    assert_eq!(done["ok"], true, "{done:#}");
    assert_eq!(change_states_of(repo, "login").len(), 1);
    dir
}

/// migrate.lint.08
#[test]
fn migrate_lint_08_an_approval_line_newer_than_the_record_is_named_and_approves_nothing() {
    let dir = repo_with_a_folded_approval();
    let repo = dir.path();
    let first = change_states_of(repo, "login");
    // A branch that held no record wrote the line with an older canon, and it was merged after the fold.
    write(
        repo,
        ".canon/changes/login/brief.md",
        &approved_brief("Sign in by mail.", "2026-12-10T05:28:05Z").0,
    );
    // The same run folds another approval, so it has a plan without that line.
    write(
        repo,
        ".canon/changes/logout/brief.md",
        &approved_brief("Sign out.", "2026-12-09T13:39:17Z").0,
    );

    let said = text(&run(repo, &["migrate"], &[]));
    for line in [
        "keep .canon/changes/login/brief.md",
        "2026-12-10T05:28:05Z is not read",
        "canon briefs approve login",
    ] {
        assert!(said.contains(line), "missing {line:?} in:\n{said}");
    }
    migrate(repo);
    assert_eq!(change_states_of(repo, "login"), first);
    assert_eq!(change_states_of(repo, "logout").len(), 1);
}

/// migrate.lint.09
#[test]
fn migrate_lint_09_an_approval_line_lifts_no_record_that_closed_the_change() {
    for (closed, activity) in [
        ("dropped", "drop"),
        ("deferred", "deferral"),
        ("reopened", "reopening"),
    ] {
        let dir = repo_with_a_folded_approval();
        let repo = dir.path();
        // The record of the change says `closed`, and no record of an approval stands beside it.
        let mut state = change_states_of(repo, "login").remove(0);
        for path in std::fs::read_dir(repo.join(".canon/ledger/kind=change_state")).unwrap() {
            std::fs::remove_file(path.unwrap().path()).unwrap();
        }
        state["state"] = json!(closed);
        state["activity"] = json!(activity);
        state.as_object_mut().unwrap().remove("digest");
        let digest = canon_model::record_jcs_digest(&state).unwrap();
        state["digest"] = json!(digest);
        write(
            repo,
            ".canon/ledger/kind=change_state/login_closed.json",
            &state.to_string(),
        );
        write(
            repo,
            ".canon/changes/login/brief.md",
            &approved_brief("Sign in by mail.", "2026-12-10T05:28:05Z").0,
        );
        write(
            repo,
            ".canon/changes/logout/brief.md",
            &approved_brief("Sign out.", "2026-12-09T13:39:17Z").0,
        );

        migrate(repo);
        let states = change_states_of(repo, "login");
        assert_eq!(states.len(), 1, "{closed}: {states:#?}");
        assert_eq!(states[0]["state"], closed, "{states:#?}");
    }
}

/// migrate.lint.10
#[test]
fn migrate_lint_10_a_brief_that_is_left_in_the_old_format_does_not_hold_the_policy_up() {
    let dir = repo_with("reviews: { max_rounds: 3 }\n");
    let repo = dir.path();
    write(
        repo,
        ".canon/changes/named/brief.md",
        "---\ntouches: []\n---\n# Names\n\n<!-- canon:hint keep -->\n",
    );
    let preview = answer(repo, &["migrate"]);
    assert!(preview["data"]["policy"].is_object(), "{preview:#}");
    let said = text(&run(repo, &["migrate"], &[]));
    assert!(
        said.contains("keep .canon/changes/named/brief.md"),
        "{said}"
    );

    migrate(repo);
    assert!(policy(repo).contains("\nlint:\n"));
    let after = answer(repo, &["migrate"]);
    assert!(after["data"]["policy"].is_null(), "{after:#}");
    let said = text(&run(repo, &["migrate"], &[]));
    for line in ["nothing to migrate", "keep .canon/changes/named/brief.md"] {
        assert!(said.contains(line), "missing {line:?} in:\n{said}");
    }
}

/// migrate.lint.11
#[test]
fn migrate_lint_11_while_an_old_key_is_left_the_gate_grades_no_lint_rule() {
    let dir = lint_repo::repo();
    let repo = dir.path();
    drop_evidence(repo);
    write_policy(repo, "spec_coverage: {}\nstaleness: { mode: off }\n");
    let (code, data) = lint_repo::gate(repo);
    assert_ne!(code, Some(0), "{data:#}");
    let violations = data["violations"].as_array().unwrap();
    assert!(
        violations
            .iter()
            .all(|violation| violation["rule"].is_null()),
        "{data:#}"
    );
    assert!(
        violations.iter().any(|violation| violation["message"]
            .as_str()
            .unwrap()
            .contains("canon migrate")),
        "{data:#}"
    );
}
