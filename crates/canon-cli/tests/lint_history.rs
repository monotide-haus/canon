//! What an approval keeps of the lint rules, how the policy is read back, and what a wrong `lint` section or a history that
//! does not read does, through the built `canon` binary.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Output;

use canon_gate::lint::{FIXED_BRIEF_RULES, RULES};
use canon_model::paths::{POLICY_APPROVAL_FILE, POLICY_FILE};
use serde_json::{Value, json};
use tempfile::TempDir;

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env("CANON_ACTOR", "agent-a")
        .output()
        .expect("spawn canon binary")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(out)))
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

/// A repository whose one subject can be shipped, with `policy` and no approval.
fn repo_with(policy: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../conformance/cases/subject-ship-allowed/repo"),
        dir.path(),
    );
    let _ = std::fs::remove_file(dir.path().join(POLICY_APPROVAL_FILE));
    std::fs::write(dir.path().join(POLICY_FILE), policy).unwrap();
    dir
}

/// Approves `policy` and returns the approval.
fn approve(repo: &Path, policy: &str) -> Value {
    std::fs::write(repo.join(POLICY_FILE), policy).unwrap();
    let out = canon(repo, &["policy", "approve", "--approver", "owner"]);
    assert!(out.status.success(), "{}", text(&out));
    approval(repo)
}

fn approval(repo: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(repo.join(POLICY_APPROVAL_FILE)).unwrap()).unwrap()
}

/// Every file under `dir` with its bytes.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.insert(path.clone(), std::fs::read(path).unwrap());
        }
    }
    out
}

/// The rules `canon policy get --json` lists, by name.
fn rules(repo: &Path) -> BTreeMap<String, Value> {
    let body = json_of(&canon(repo, &["policy", "get", "--json"]));
    body["data"]["rules"]
        .as_array()
        .unwrap_or_else(|| panic!("{body}"))
        .iter()
        .map(|line| (line["rule"].as_str().unwrap().to_string(), line.clone()))
        .collect()
}

/// gate.lint.06: whatever canon does not know in the section, and a level on what is no lint, fails the gate, on in advisory
/// mode as well, and no approval takes it.
#[test]
fn gate_lint_06_a_wrong_section_fails_the_gate_and_is_not_approved() {
    let fixed = FIXED_BRIEF_RULES[0];
    let cases = [
        (
            "evidence-mising: warn",
            "lint.rules.evidence-mising",
            "evidence-missing",
        ),
        (
            "ci-run: { level: warn, options: { rounds: 3 } }",
            "lint.rules.ci-run.options.rounds",
            "min_cases",
        ),
        (
            "ci-run: require",
            "lint.rules.ci-run",
            "off, hint, info, warn, error",
        ),
        (
            "evidence-stale: { level: warn, options: { max_commits_behind: lots } }",
            "lint.rules.evidence-stale.options.max_commits_behind",
            "a whole number",
        ),
        (
            "audit-missing: error",
            "lint.rules.audit-missing.options.rate",
            "a number from 0 to 1",
        ),
        (
            "record-digest-mismatch: warn",
            "lint.rules.record-digest-mismatch",
            "is no lint rule",
        ),
        (
            "self-verification: warn",
            "lint.rules.self-verification",
            "is no lint rule",
        ),
        (
            &format!("{fixed}: warn"),
            &format!("lint.rules.{fixed}"),
            "takes no level",
        ),
    ];
    let until = (chrono::Utc::now() + chrono::Duration::days(5)).format("%Y-%m-%d");
    for (rule, entry, allowed) in cases {
        for advisory in [false, true] {
            let mut policy = format!("lint: {{ rules: {{ {rule} }} }}\n");
            if advisory {
                policy.push_str(&format!("advisory: {{ until: {until}, reason: why }}\n"));
            }
            let dir = repo_with(&policy);
            let repo = dir.path();
            if advisory {
                // The mode is on only under an approval of these very bytes, which canon itself would not write.
                let held = json!({
                    "policy_digest": canon_cli::policy_approval::policy_digest(policy.as_bytes()),
                    "approved_by": "owner",
                    "approved_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                    "note": null,
                });
                std::fs::write(repo.join(POLICY_APPROVAL_FILE), held.to_string()).unwrap();
                let status = json_of(&canon(repo, &["status", "--json"]));
                assert_eq!(status["data"]["advisoryMode"]["on"], true, "{status}");
            }
            let gate = canon(repo, &["gate", "check", "--json"]);
            assert_eq!(gate.status.code(), Some(1), "{rule}: {}", text(&gate));
            let body = json_of(&gate);
            let violations = body["data"]["violations"].as_array().unwrap();
            assert!(
                violations.iter().any(|violation| {
                    violation["subject"] == *entry
                        && violation["message"].as_str().unwrap().contains(allowed)
                }),
                "{rule}: {body}"
            );

            let before = files(repo);
            let refused = canon(
                repo,
                &["policy", "approve", "--approver", "owner", "--json"],
            );
            assert_eq!(refused.status.code(), Some(2), "{rule}: {}", text(&refused));
            let error = &json_of(&refused)["error"];
            assert_eq!(error["code"], "CONFIG_INVALID", "{rule}: {error}");
            assert_eq!(error["reason"], "POLICY", "{rule}: {error}");
            assert!(
                error["message"].as_str().unwrap().contains(entry),
                "{rule}: {error}"
            );
            assert!(before == files(repo), "{rule}: nothing is written");
        }
    }
}

/// gate.lint.10, the read-back: every rule is listed with its level and options, whether the policy writes it or not.
#[test]
fn gate_lint_10_the_read_back_lists_every_rule() {
    let dir = repo_with("");
    let repo = dir.path();
    approve(
        repo,
        "lint: { rules: { evidence-missing: off, prose.sentence-length: info, review-missing: error } }\n",
    );
    let lines = rules(repo);
    assert_eq!(lines.len(), RULES.len());
    let shown = text(&canon(repo, &["policy", "get"]));
    for spec in &RULES {
        let line = &lines[spec.id.as_str()];
        assert_eq!(line["default"], spec.default.as_str(), "{line}");
        assert!(line["options"].is_object(), "{line}");
        let level = line["level"].as_str().unwrap();
        assert!(
            shown.contains(&format!("\n  {}: {level}", spec.id)),
            "{}: {shown}",
            spec.id
        );
    }
    let level = |rule: &str| lines[rule]["level"].clone();
    assert_eq!(level("evidence-missing"), "off");
    assert_eq!(level("prose.sentence-length"), "info");
    assert_eq!(level("review-missing"), "error");
    assert_eq!(
        lines["review-missing"]["options"],
        json!({ "scope": ["verifying", "shipped"], "distinct_actor": true })
    );
    // Not written: the defaults.
    assert_eq!(level("open-blocker"), "off");
    assert_eq!(
        lines["evidence-stale"]["options"],
        json!({ "max_commits_behind": 50, "surface_scoped": true })
    );
    assert_eq!(
        lines["evidence-stale"]["since"],
        json!({ "kind": "beginning" })
    );
}

/// policy.lint.03: an approval adds the rules and keys it changed at its own time, and nothing when nothing changed.
#[test]
fn policy_lint_03_an_approval_records_only_what_changed() {
    let policy = |rounds: u32, lanes: &str, routing: &str, comment: &str| {
        format!(
            "{comment}risk_routing: {{ {routing} }}\nlint:\n  exclude_lanes: [{lanes}]\n  rules:\n    review-rounds: {{ level: error, options: {{ max_rounds: {rounds} }} }}\n    test-missing: error\n"
        )
    };
    let dir = repo_with("");
    let repo = dir.path();
    // The first approval, given earlier.
    let mut first = approve(repo, &policy(5, "process", "high: true", ""));
    assert_eq!(first["history"].as_array().unwrap().len(), 1, "{first}");
    let earlier = "2026-01-02T03:04:05Z";
    first["approved_at"] = json!(earlier);
    first["history"][0]["at"] = json!(earlier);
    std::fs::write(repo.join(POLICY_APPROVAL_FILE), first.to_string()).unwrap();

    let second = approve(repo, &policy(3, "process", "high: true", ""));
    assert_eq!(
        second["history"][1],
        json!({
            "at": second["approved_at"],
            "rules": { "review-rounds": { "level": "error", "options": { "max_rounds": 3 } } },
        })
    );
    let third = approve(
        repo,
        &policy(3, "docs, process", "high: true, low: true", ""),
    );
    assert_eq!(
        third["history"][2],
        json!({
            "at": third["approved_at"],
            "exclude_lanes": ["docs", "process"],
            "risk_routing": { "high": true, "low": true },
        })
    );
    let fourth = approve(
        repo,
        &policy(3, "docs, process", "high: true, low: true", "# why\n"),
    );
    assert_ne!(fourth["policy_digest"], third["policy_digest"]);
    assert_eq!(fourth["history"], third["history"]);

    let lines = rules(repo);
    let since = |rule: &str| lines[rule]["since"].clone();
    assert_eq!(
        since("review-rounds"),
        json!({ "kind": "approval", "at": second["approved_at"] })
    );
    assert_eq!(
        since("test-missing"),
        json!({ "kind": "approval", "at": earlier })
    );
    assert_eq!(since("evidence-steps"), json!({ "kind": "beginning" }));
    let shown = text(&canon(repo, &["policy", "get"]));
    assert!(
        shown.contains(&format!(
            "  test-missing: error, default warn, since {earlier}\n"
        )),
        "{shown}"
    );
}

/// policy.lint.10: a history that does not read fails the gate and holds a write a rule judges.
#[test]
fn policy_lint_10_a_history_that_does_not_read_fails_the_gate_and_the_write() {
    let step = |at: &str| json!({ "at": at, "rules": { "ci-run": { "level": "warn" } } });
    for (history, said) in [
        (
            json!([{ "at": "2026-01-01T00:00:00Z", "rules": { "no-such-rule": { "level": "warn" } } }]),
            "no-such-rule",
        ),
        (
            json!([{ "at": "2026-01-01T00:00:00Z", "rules": { "review-rounds": { "level": "error", "options": { "max_rounds": "three" } } } }]),
            "three",
        ),
        (
            json!([{ "rules": { "ci-run": { "level": "warn" } } }]),
            "at",
        ),
        (
            json!([step("2026-02-01T00:00:00Z"), step("2026-01-01T00:00:00Z")]),
            "earlier",
        ),
        // a step of a day to come would spare every record written until then
        (json!([step("2099-01-01T00:00:00Z")]), "ahead of now"),
        (Value::Null, "history"),
    ] {
        let dir = repo_with("");
        let repo = dir.path();
        let mut approval = approve(repo, "lint: { rules: { review-missing: error } }\n");
        approval["history"] = history.clone();
        std::fs::write(repo.join(POLICY_APPROVAL_FILE), approval.to_string()).unwrap();

        let gate = canon(repo, &["gate", "check"]);
        assert_eq!(gate.status.code(), Some(1), "{history}: {}", text(&gate));
        assert!(
            text(&gate).contains("policy approval unreadable") && text(&gate).contains(said),
            "{history}: {}",
            text(&gate)
        );

        let before = files(repo);
        let ship = canon(
            repo,
            &["subjects", "move", "checkout", "--to", "shipped", "--json"],
        );
        assert_eq!(ship.status.code(), Some(2), "{history}: {}", text(&ship));
        assert_eq!(
            json_of(&ship)["error"]["code"],
            "POLICY_APPROVAL_CORRUPT",
            "{history}"
        );
        assert!(before == files(repo), "{history}: nothing is written");
    }
}

#[test]
fn an_approval_says_when_the_text_approved_before_is_gone() {
    let dir = repo_with("");
    let repo = dir.path();
    // As a canon before the `lint` section approved it.
    let old = json!({
        "policy_digest": format!("sha256:{}", "a".repeat(64)),
        "approved_by": "owner",
        "approved_at": "2026-10-09T00:00:00Z",
        "note": null,
    });
    std::fs::write(repo.join(POLICY_APPROVAL_FILE), old.to_string()).unwrap();
    // Never committed, so the text the approval covers is nowhere.
    std::fs::write(
        repo.join(POLICY_FILE),
        "lint: { rules: { review-missing: error } }\n",
    )
    .unwrap();
    let out = canon(
        repo,
        &["policy", "approve", "--approver", "owner", "--json"],
    );
    assert_eq!(json_of(&out)["data"]["historyLost"], true, "{}", text(&out));
    let steps = approval(repo)["history"].clone();
    assert_eq!(steps.as_array().unwrap().len(), 1, "{steps}");
    let again = canon(
        repo,
        &["policy", "approve", "--approver", "other", "--json"],
    );
    assert!(json_of(&again)["data"].get("historyLost").is_none());
    assert_eq!(approval(repo)["history"], steps);
}

/// policy.lint.03: a step lies after the one before it, by a clock that lags or within one instant as well.
#[test]
fn a_step_of_the_history_lies_after_the_one_before_it() {
    let dir = repo_with("");
    let repo = dir.path();
    let mut held = approve(repo, "lint: { rules: { review-missing: warn } }\n");
    let later = (chrono::Utc::now() + chrono::TimeDelta::hours(1)).to_rfc3339();
    held["history"][0]["at"] = json!(later);
    std::fs::write(repo.join(POLICY_APPROVAL_FILE), held.to_string()).unwrap();
    let steps = approve(repo, "lint: { rules: { review-missing: error } }\n")["history"].clone();
    let at = |step: usize| {
        chrono::DateTime::parse_from_rfc3339(steps[step]["at"].as_str().unwrap()).unwrap()
    };
    assert!(at(1) > at(0), "{steps}");
}

/// A key written twice leaves a text that says no value: its rules are not dropped without a word, and it is not approved.
#[test]
fn a_key_written_twice_anywhere_is_no_policy() {
    let dir = repo_with(
        "risk_routing:\n  security: true\n  security: true\nlint:\n  rules:\n    review-missing: error\n",
    );
    let repo = dir.path();
    let approved = canon(
        repo,
        &["policy", "approve", "--approver", "owner", "--json"],
    );
    assert_eq!(approved.status.code(), Some(2), "{}", text(&approved));
    assert_eq!(json_of(&approved)["error"]["code"], "CONFIG_INVALID");
    assert!(!repo.join(POLICY_APPROVAL_FILE).exists());
    let gate = canon(repo, &["gate", "check"]);
    assert_eq!(gate.status.code(), Some(1), "{}", text(&gate));
    assert!(text(&gate).contains("duplicate entry"), "{}", text(&gate));
    let before = files(repo);
    let ship = canon(
        repo,
        &["subjects", "move", "checkout", "--to", "shipped", "--json"],
    );
    assert_eq!(ship.status.code(), Some(2), "{}", text(&ship));
    assert!(before == files(repo), "nothing is written");
}

/// Deleting an approved policy switches nothing off: it fails closed as a changed one does.
#[test]
fn a_policy_that_is_gone_beside_its_approval_fails_closed() {
    let dir = repo_with("");
    let repo = dir.path();
    approve(repo, "lint: { rules: { review-missing: error } }\n");
    std::fs::remove_file(repo.join(POLICY_FILE)).unwrap();
    assert_eq!(rules(repo)["review-missing"]["level"], "error");
    let gate = canon(repo, &["gate", "check"]);
    assert_eq!(gate.status.code(), Some(1), "{}", text(&gate));
    assert!(
        text(&gate).contains("policy changed since approval"),
        "{}",
        text(&gate)
    );
    let before = files(repo);
    let ship = canon(
        repo,
        &["subjects", "move", "checkout", "--to", "shipped", "--json"],
    );
    assert_eq!(ship.status.code(), Some(2), "{}", text(&ship));
    assert!(before == files(repo), "nothing is written");
}

/// What nobody approved asks no rule for less than its default.
#[test]
fn a_policy_nobody_approved_lowers_no_rule() {
    let dir = repo_with(
        "lint: { rules: { brief-unapproved: off, evidence-stale: hint, review-missing: error } }\n",
    );
    let rules = rules(dir.path());
    for (rule, level) in [
        ("brief-unapproved", "error"),
        ("evidence-stale", "error"),
        ("review-missing", "error"),
    ] {
        assert_eq!(rules[rule]["level"], level, "{}", rules[rule]);
    }
}
