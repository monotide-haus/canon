use canon_model::files::approval::PolicyApproval;
use canon_policy::SchemaRegistry;
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::policy::{PolicyDiagnostic, PolicyResolution};

fn time(text: &str) -> DateTime<Utc> {
    canon_model::timestamp::parse(text).unwrap()
}

fn record(text: &str) -> At {
    At::Record(time(text))
}

/// A repository whose policy is approved the way `canon policy approve` does it.
struct Repo {
    dir: TempDir,
    approved: Option<(String, PolicyApproval)>,
}

impl Repo {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
        Self {
            dir,
            approved: None,
        }
    }

    fn write(&self, policy: &str) {
        std::fs::write(self.dir.path().join(".canon/policy.yaml"), policy).unwrap();
    }

    /// Approves `policy` at `at` and returns the history the approval keeps.
    fn approve(&mut self, policy: &str, at: &str) -> Option<serde_json::Value> {
        self.write(policy);
        let before = match &self.approved {
            None => Before::Never,
            Some((text, approval)) => approval
                .history
                .as_deref()
                .map_or(Before::Text(text), Before::History),
        };
        let next = next_history(policy, before, time(at)).unwrap();
        assert!(!next.lost);
        self.keep(policy, at, next.steps);
        self.approved
            .as_ref()
            .and_then(|(_, approval)| approval.history.as_ref())
            .map(|steps| serde_json::to_value(steps).unwrap())
    }

    fn keep(
        &mut self,
        policy: &str,
        at: &str,
        history: Option<Vec<canon_model::files::approval::PolicyHistoryStep>>,
    ) {
        let approval = PolicyApproval {
            format: Some(2),
            policy_digest: policy_digest(policy.as_bytes()),
            approved_by: "owner".to_string(),
            approved_at: at.to_string(),
            meaning: None,
            note: None,
            relay: None,
            on_behalf_of: None,
            quoted_from: None,
            operation_id: None,
            history,
        };
        std::fs::write(
            self.dir.path().join(".canon/policy.approval.json"),
            serde_json::to_string(&approval).unwrap(),
        )
        .unwrap();
        self.approved = Some((policy.to_string(), approval));
    }

    fn lint(&self) -> LintPolicy {
        PolicyResolution::resolve(self.dir.path(), &SchemaRegistry::load()).lint
    }
}

fn stale(commits: u32) -> String {
    format!(
        "lint: {{ rules: {{ evidence-stale: {{ level: error, options: {{ max_commits_behind: {commits} }} }} }} }}\n"
    )
}

/// Whether evidence that many commits behind is stale under the settings.
fn behind(commits: u32) -> impl Fn(&Settings) -> bool {
    move |settings| match &settings.rule(RuleId::EVIDENCE_STALE).options {
        Options::Stale {
            max_commits_behind, ..
        } => {
            commits
                > max_commits_behind
                    .resolve(&json!({}), time("2027-01-01"))
                    .unwrap()
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_rule_switched_on_spares_the_records_before_its_approval() {
    let mut repo = Repo::new();
    repo.approve("lint: {}\n", "2027-01-01T00:00:00Z");
    repo.approve(
        "lint: { rules: { review-missing: error } }\n",
        "2027-02-01T00:00:00Z",
    );
    let lint = repo.lint();
    let judge = |at| lint.judge(RuleId::REVIEW_MISSING, at, |_| true);
    assert_eq!(judge(record("2027-01-31")), Outcome::Spared);
    assert_eq!(judge(record("2027-02-01")), Outcome::Broken(Level::Error));
    assert_eq!(judge(At::Now), Outcome::Broken(Level::Error));
    assert_eq!(
        lint.judge(RuleId::REVIEW_MISSING, record("2027-01-31"), |_| false),
        Outcome::Clear
    );
    assert_eq!(
        lint.since(RuleId::REVIEW_MISSING),
        Since::Approval(time("2027-02-01"))
    );
}

#[test]
fn a_tightened_rule_keeps_the_old_value_for_the_records_before_it_whatever_is_approved_next() {
    let mut repo = Repo::new();
    repo.approve(&stale(300), "2027-01-01T00:00:00Z");
    repo.approve(&stale(200), "2027-02-01T00:00:00Z");
    for _ in 0..2 {
        let lint = repo.lint();
        let judge = |at, commits| lint.judge(RuleId::EVIDENCE_STALE, record(at), behind(commits));
        assert_eq!(judge("2027-01-15", 310), Outcome::Broken(Level::Error));
        assert_eq!(judge("2027-01-15", 250), Outcome::Spared);
        assert_eq!(judge("2027-02-15", 201), Outcome::Broken(Level::Error));
        assert_eq!(judge("2027-02-15", 200), Outcome::Clear);
        // Another rule approved later changes nothing of it.
        repo.approve(
            "lint: { rules: { evidence-stale: { level: error, options: { max_commits_behind: 200 } }, audit-missing: off, ci-run: warn } }\n",
            "2027-03-01T00:00:00Z",
        );
    }
}

#[test]
fn a_loosened_rule_is_loose_for_every_record() {
    let mut repo = Repo::new();
    repo.approve(&stale(200), "2027-01-01T00:00:00Z");
    repo.approve(&stale(300), "2027-02-01T00:00:00Z");
    let lint = repo.lint();
    for at in ["2027-01-15", "2027-02-15"] {
        let judge = |commits| lint.judge(RuleId::EVIDENCE_STALE, record(at), behind(commits));
        assert_eq!(judge(250), Outcome::Clear);
        assert_eq!(judge(301), Outcome::Broken(Level::Error));
    }
}

#[test]
fn a_changed_level_never_raises_an_earlier_record_and_lowers_it_at_once() {
    let mut repo = Repo::new();
    let policy = |level: &str| format!("lint: {{ rules: {{ test-missing: {level} }} }}\n");
    let judge = |repo: &Repo, at| {
        repo.lint()
            .judge(RuleId::TEST_MISSING, record(at), |_| true)
    };
    repo.approve(&policy("warn"), "2027-01-01T00:00:00Z");
    repo.approve(&policy("error"), "2027-02-01T00:00:00Z");
    assert_eq!(judge(&repo, "2027-01-15"), Outcome::Broken(Level::Warn));
    assert_eq!(judge(&repo, "2027-02-15"), Outcome::Broken(Level::Error));
    repo.approve(&policy("info"), "2027-03-01T00:00:00Z");
    for at in ["2027-01-15", "2027-02-15", "2027-03-15"] {
        assert_eq!(judge(&repo, at), Outcome::Broken(Level::Info), "{at}");
    }
    repo.approve(&policy("off"), "2027-04-01T00:00:00Z");
    assert_eq!(judge(&repo, "2027-02-15"), Outcome::Clear);
}

#[test]
fn a_policy_nobody_approved_judges_what_is_written_now_and_no_earlier_record() {
    let repo = Repo::new();
    repo.write("risk_routing: { high: true }\nlint: { rules: { review-missing: error, evidence-missing: { level: error, options: { scope: all } } } }\n");
    let lint = repo.lint();
    assert_eq!(
        lint.judge(RuleId::REVIEW_MISSING, At::Now, |_| true),
        Outcome::Broken(Level::Error)
    );
    assert_eq!(
        lint.judge(RuleId::REVIEW_MISSING, record("2026-01-01"), |_| true),
        Outcome::Spared
    );
    assert_eq!(lint.since(RuleId::REVIEW_MISSING), Since::Unapproved);
    // What the policy leaves at its default judges every record, and so does a change of nothing.
    assert_eq!(
        lint.judge(RuleId::EVIDENCE_STEPS, record("2026-01-01"), |_| true),
        Outcome::Broken(Level::Error)
    );
    assert_eq!(lint.since(RuleId::EVIDENCE_STEPS), Since::Beginning);
    assert!(
        lint.settings_at(record("2026-01-01"))
            .risk_routing()
            .is_empty()
    );
    assert_eq!(lint.settings_at(At::Now).risk_routing().len(), 1);
}

#[test]
fn a_record_older_than_the_first_step_is_judged_by_the_defaults() {
    let mut repo = Repo::new();
    repo.approve(
        "lint: { exclude_lanes: [process], rules: { evidence-stale: { level: error, options: { max_commits_behind: 10 } }, test-missing: error, ci-run: error } }\n",
        "2027-02-01T00:00:00Z",
    );
    let lint = repo.lint();
    let old = record("2020-01-01");
    let judge = |commits| lint.judge(RuleId::EVIDENCE_STALE, old, behind(commits));
    assert_eq!(judge(51), Outcome::Broken(Level::Error));
    assert_eq!(judge(50), Outcome::Spared);
    assert_eq!(
        lint.judge(RuleId::TEST_MISSING, old, |_| true),
        Outcome::Broken(Level::Warn)
    );
    assert_eq!(lint.judge(RuleId::CI_RUN, old, |_| true), Outcome::Spared);
    assert!(lint.settings_at(old).exclude_lanes().is_empty());
}

/// policy.lint.09: a rule with a release date judges the records written since that day, whatever the policy says or leaves
/// out, and at its default of `warn` it holds nothing.
#[test]
fn policy_lint_09_a_rule_a_later_canon_adds_judges_only_records_since_its_release() {
    let lint = LintPolicy::default();
    let added = RuleSpec {
        since: Some("2027-05-01"),
        ..*RuleId::TEST_MISSING.spec()
    };
    assert_eq!(added.default, Level::Warn);
    assert!(!lint.is_written(added.id));
    let judge = |at| lint.judge_row(&added, record(at), |_| true);
    assert_eq!(judge("2027-04-30T23:59:59Z"), Outcome::Spared);
    let Outcome::Broken(level) = judge("2027-05-01") else {
        panic!("the later record is one");
    };
    assert_eq!(level, Level::Warn);
    assert!(!level.blocks(), "the gate exits 0");
}

#[test]
fn a_step_holds_only_what_its_approval_changed() {
    let mut repo = Repo::new();
    let first = "risk_routing: { high: true }\nlint: { exclude_lanes: [process, docs], rules: { review-rounds: { level: error, options: { max_rounds: 3 } }, audit-missing: { level: warn, options: { rate: 1 } }, evidence-missing: error } }\n";
    let steps = repo.approve(first, "2027-01-01T00:00:00Z").unwrap();
    assert_eq!(
        steps,
        json!([{
            "at": "2027-01-01T00:00:00Z",
            "rules": {
                "review-rounds": { "level": "error", "options": { "max_rounds": 3 } },
                "audit-missing": { "level": "warn", "options": { "rate": 1.0, "seed": "", "scope": ["verifying", "shipped"] } },
            },
            "exclude_lanes": ["docs", "process"],
            "risk_routing": { "high": true },
        }]),
        "evidence-missing says its default and is no change"
    );
    // The same settings written another way.
    let same = "# reviewed\nrisk_routing: { high: true }\nlint: { rules: { audit-missing: { level: warn, options: { scope: [shipped, verifying], rate: 1.0 } }, review-rounds: { level: error, options: { max_rounds: 3 } } }, exclude_lanes: [docs, process] }\n";
    assert_eq!(repo.approve(same, "2027-02-01T00:00:00Z").unwrap(), steps);
    let fewer = repo
        .approve(
            "lint: { rules: { audit-missing: { level: warn, options: { rate: 1 } } } }\n",
            "2027-03-01T00:00:00Z",
        )
        .unwrap();
    assert_eq!(
        fewer[1],
        json!({
            "at": "2027-03-01T00:00:00Z",
            "rules": { "review-rounds": null },
            "exclude_lanes": [],
            "risk_routing": {},
        })
    );
    let lint = repo.lint();
    assert_eq!(
        lint.since(RuleId::AUDIT_MISSING),
        Since::Approval(time("2027-01-01"))
    );
    // The clock of another machine never puts a step before the one it follows.
    let skewed = repo.approve(same, "2027-02-15T00:00:00Z").unwrap();
    assert_eq!(skewed[2]["at"], "2027-03-01T00:00:00.000000001Z");
    // the history with both steps still reads: nothing is lost by the next approval
    repo.approve(same, "2027-03-02T00:00:00Z");
}

#[test]
fn a_policy_without_the_section_starts_a_history_only_when_what_a_rule_asks_by_changes() {
    let mut repo = Repo::new();
    assert_eq!(
        repo.approve("risk_routing: { high: true }\n", "2027-01-01T00:00:00Z"),
        None
    );
    let old = record("2026-01-01");
    let routed = |repo: &Repo| {
        repo.lint()
            .settings_at(old)
            .risk_routing()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(routed(&repo), ["high"]);
    assert_eq!(
        repo.approve(
            "schema: 1\nrisk_routing: { high: true }\n",
            "2027-02-01T00:00:00Z"
        ),
        None
    );
    let steps = repo
        .approve(
            "risk_routing: { high: true, low: { cel: \"true\" } }\n",
            "2027-03-01T00:00:00Z",
        )
        .unwrap();
    assert_eq!(
        steps,
        json!([
            { "at": "1970-01-01T00:00:00Z", "risk_routing": { "high": true } },
            { "at": "2027-03-01T00:00:00Z", "risk_routing": { "high": true, "low": { "cel": "true" } } },
        ])
    );
    assert_eq!(routed(&repo), ["high"]);
}

/// The whole of what the old keys could say, and the section it becomes.
const OLD: &str = "reviews: { max_rounds: 3, since: 2026-12-23 }
staleness: { mode: warn, max_commits_behind: { cel: \"300\" }, surface_scoped: false }
test_targets: { mode: require }
spec_coverage:
  require_evidence: true
  scope: [building, verifying]
  exclude_lanes: [process]
  require_cases: [failure]
  require_review: { distinct_actor: false }
  require_audit: { rate: 0.5, seed: again, scope: [] }
  require_ci_run: { min_cases: 2 }
  require_proof: { mode: warn }
  disallow_unowned: true
  disallow_dangling_references: true
experimental: { evidence_binding: { mode: require, strength: report, case: [happy], lane: [web], scope: [shipped] } }
";

const NEW: &str = "exclude_lanes: [process]
rules:
  review-rounds: { level: error, options: { max_rounds: 3 } }
  evidence-stale: { level: warn, options: { max_commits_behind: { cel: \"300\" }, surface_scoped: false } }
  test-missing: error
  evidence-steps: { level: error, options: { scope: [building, verifying] } }
  evidence-missing: { level: error, options: { scope: [building, verifying] } }
  evidence-divergent: { level: error, options: { scope: [building, verifying] } }
  case-missing: { level: error, options: { scope: [building, verifying], cases: [failure] } }
  review-missing: { level: error, options: { distinct_actor: false } }
  open-blocker: error
  blocker-unverified: { level: error, options: { distinct_actor: false } }
  audit-missing: { level: error, options: { rate: 0.5, seed: again, scope: all } }
  ci-run: { level: error, options: { min_cases: 2 } }
  proof-level: warn
  scenario-unowned: error
  reference-dangling: error
  evidence-binding: { level: error, options: { strength: report, cases: [happy], lanes: [web], scope: [shipped] } }
";

fn yaml(text: &str) -> Value {
    serde_yaml::from_str(text).unwrap()
}

#[test]
fn every_old_key_becomes_the_rule_that_asks_the_same() {
    let moved = moved(&yaml(OLD)).unwrap().unwrap();
    assert_eq!(serde_yaml::to_value(&moved.lint).unwrap(), yaml(NEW));
    assert_eq!(moved.rounds_since, Some(time("2026-12-23")));
    assert_eq!(moved.old_keys, OLD_KEYS);

    let less = |policy: &str| super::moved(&yaml(policy)).unwrap();
    assert_eq!(less("trust_required: {}\n"), None);
    let nothing = less(
        "spec_coverage: { require_evidence: false, require_cases: [] }\nstaleness: {}\ntest_targets: {}\nexperimental: {}\n",
    )
    .unwrap();
    assert_eq!(nothing.lint, LintSection::default());
    assert_eq!(nothing.old_keys.len(), 4);
    let empty_scope = less("spec_coverage: { require_evidence: true, scope: [], require_review: { scope: [], block_on_findings: false } }\n").unwrap();
    assert_eq!(
        serde_yaml::to_value(&empty_scope.lint).unwrap(),
        yaml(
            "rules: { evidence-missing: { level: error, options: { scope: all } }, evidence-divergent: { level: error, options: { scope: all } }, review-missing: { level: error, options: { scope: all } } }"
        )
    );
}

#[test]
fn an_old_key_that_does_not_read_is_named_and_never_guessed() {
    for (policy, key, said) in [
        ("reviews: { max_rounds: 0 }", "reviews", "`0`"),
        ("reviews: { max_rounds: 3, since: soon }", "reviews", "soon"),
        ("reviews: null", "reviews", "null"),
        ("staleness: { mode: loud }", "staleness", "loud"),
        ("staleness: { mod: warn }", "staleness", "`mod`"),
        ("staleness: { max_commits_behind: -1 }", "staleness", "-1"),
        ("test_targets: { mode: off }", "test_targets", "off"),
        (
            "spec_coverage: { scope: [done], require_evidence: true }",
            "spec_coverage",
            "done",
        ),
        (
            "spec_coverage: { exclude_lanes: [A B] }",
            "spec_coverage",
            "A B",
        ),
        (
            "spec_coverage: { require_audit: {} }",
            "spec_coverage",
            "rate",
        ),
        (
            "spec_coverage: { require_proof: { mode: off } }",
            "spec_coverage",
            "off",
        ),
        (
            "experimental: { evidence_binding: { strength: strong } }",
            "experimental",
            "strong",
        ),
    ] {
        let problems = moved(&yaml(policy)).unwrap_err();
        assert!(!problems.is_empty(), "{policy}");
        for problem in problems {
            assert_eq!(problem.key, key, "{policy}");
            assert!(problem.detail.contains(said), "{policy}: {problem}");
        }
    }
}

/// migrate.lint.02: nothing is taken from an old key or from the section beside it, and no approval takes the policy.
#[test]
fn migrate_lint_02_a_policy_with_an_old_key_says_no_rule_and_is_not_approved() {
    let beside = format!("{OLD}lint: {{ rules: {{ ci-run: warn, no-such-rule: warn }} }}\n");
    for policy in [OLD, &beside] {
        let mut repo = Repo::new();
        repo.keep(OLD, "2027-01-01T00:00:00Z", None);
        repo.write(policy);
        let lint = repo.lint();
        let [problem] = lint.problems() else {
            panic!("{:?}", lint.problems());
        };
        assert!(problem.is_old_key());
        assert_eq!(problem.entry, OLD_KEYS.join(", "));
        assert!(problem.detail.contains("`canon migrate`"), "{problem}");
        assert!(!lint.is_section());
        for spec in &RULES {
            assert!(!lint.is_written(spec.id));
            assert_eq!(*lint.now(spec.id), Setting::default_of(spec.id));
        }
        let refused = next_history(policy, Before::Text(OLD), time("2027-02-01")).unwrap_err();
        assert_eq!(refused, std::slice::from_ref(problem));
        assert_eq!(problems_in(policy), refused);
    }
}

#[test]
fn a_policy_moved_by_hand_still_catches_what_its_old_keys_caught() {
    let mut repo = Repo::new();
    // An approval of a canon that still read the old keys.
    repo.keep(OLD, "2027-01-01T00:00:00Z", None);
    let new = format!(
        "lint:\n{}",
        NEW.lines()
            .map(|line| format!("  {line}\n"))
            .collect::<String>()
            .replace(
                "test-missing: error",
                "test-missing: error\n    workflow-step: warn"
            )
    );
    let steps = repo.approve(&new, "2027-02-01T00:00:00Z").unwrap();
    let ats: Vec<&str> = steps
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["at"].as_str().unwrap())
        .collect();
    assert_eq!(
        ats,
        [
            "1970-01-01T00:00:00Z",
            "2026-12-23T00:00:00Z",
            "2027-02-01T00:00:00Z"
        ]
    );
    assert_eq!(
        steps[1]["rules"],
        json!({ "review-rounds": { "level": "error", "options": { "max_rounds": 3 } } })
    );
    assert_eq!(
        steps[2]["rules"],
        json!({ "workflow-step": { "level": "warn" } })
    );
    let lint = repo.lint();
    assert_eq!(
        lint.judge(RuleId::OPEN_BLOCKER, record("2020-01-01"), |_| true),
        Outcome::Broken(Level::Error)
    );
    assert_eq!(lint.since(RuleId::OPEN_BLOCKER), Since::Beginning);
}

#[test]
fn an_approved_text_that_is_gone_is_said_and_leaves_risk_routing_as_it_was() {
    let next = next_history(
        "risk_routing: { high: true }\nlint: { rules: { ci-run: warn } }\n",
        Before::Lost,
        time("2027-01-01"),
    )
    .unwrap();
    assert!(next.lost);
    assert_eq!(
        serde_json::to_value(next.steps).unwrap(),
        json!([
            { "at": "1970-01-01T00:00:00Z", "risk_routing": { "high": true } },
            { "at": "2027-01-01T00:00:00Z", "rules": { "ci-run": { "level": "warn", "options": { "scope": ["shipped"] } } } },
        ])
    );
    // Nothing is kept for a policy without the section, so nothing is missing.
    let plain = next_history("schema: 1\n", Before::Lost, time("2027-01-01")).unwrap();
    assert_eq!((plain.steps, plain.lost), (None, false));
}

/// policy.lint.10: what is wrong with a history is said, and such a history judges as strictly as the policy says now.
#[test]
fn policy_lint_10_a_history_that_does_not_read_is_never_taken_for_none() {
    for (history, said) in [
        (
            json!([{ "at": "2027-01-01T00:00:00Z", "rules": { "no-such-rule": { "level": "warn" } } }]),
            "no-such-rule",
        ),
        (
            json!([{ "at": "2027-01-01T00:00:00Z", "rules": { "no-such-rule": null } }]),
            "no-such-rule",
        ),
        (
            json!([{ "at": "2027-01-01T00:00:00Z", "rules": { "review-rounds": { "level": "error", "options": { "max_rounds": "three" } } } }]),
            "three",
        ),
        (
            json!([{ "at": "2027-01-01T00:00:00Z", "exclude_lanes": ["A B"] }]),
            "A B",
        ),
        (
            json!([{ "at": "2027-01-01T00:00:00Z", "risk_routing": { "high": "yes" } }]),
            "high",
        ),
        (json!([{ "at": "2027-01-01" }]), "`at`"),
        (
            json!([{ "at": "2027-02-01T00:00:00Z" }, { "at": "2027-01-01T00:00:00Z" }]),
            "step 2",
        ),
    ] {
        let mut repo = Repo::new();
        let policy = "lint: { rules: { review-missing: error } }\n";
        repo.write(policy);
        repo.keep(
            policy,
            "2027-02-01T00:00:00Z",
            serde_json::from_value(history.clone()).unwrap(),
        );
        let wrong = check_history(&repo.approved.as_ref().unwrap().1).unwrap_err();
        assert!(wrong.contains(said), "{history}: {wrong}");
        assert_eq!(
            repo.lint()
                .judge(RuleId::REVIEW_MISSING, record("2020-01-01"), |_| true),
            Outcome::Broken(Level::Error),
            "{history}"
        );
    }
}

/// gate.lint.06: every wrong entry is one problem that names it and says what is allowed there, and leaves the rest alone.
#[test]
fn gate_lint_06_each_wrong_entry_is_named_with_what_is_allowed() {
    for (lint, entry, allowed) in [
        ("null", "lint", "rules"),
        ("{ rule: {} }", "lint.rule", "exclude_lanes"),
        ("{ exclude_lanes: process }", "lint.exclude_lanes", "a list"),
        ("{ rules: [ci-run] }", "lint.rules", "a mapping"),
        (
            "{ rules: { evidence-mising: warn } }",
            "lint.rules.evidence-mising",
            "evidence-missing",
        ),
        (
            "{ rules: { record-digest-mismatch: warn } }",
            "lint.rules.record-digest-mismatch",
            "no lint rule",
        ),
        (
            "{ rules: { brief.unattributed: warn } }",
            "lint.rules.brief.unattributed",
            "takes no level",
        ),
        (
            "{ rules: { ci-run: loud } }",
            "lint.rules.ci-run",
            "off, hint, info, warn, error",
        ),
        (
            "{ rules: { ci-run: { options: {} } } }",
            "lint.rules.ci-run.level",
            "off, hint, info, warn, error",
        ),
        (
            "{ rules: { ci-run: { level: warn, scope: all } } }",
            "lint.rules.ci-run.scope",
            "`options`",
        ),
        (
            "{ rules: { ci-run: { level: warn, options: { max_rounds: 3 } } } }",
            "lint.rules.ci-run.options.max_rounds",
            "scope, min_cases",
        ),
        (
            "{ rules: { task-evidence: { level: warn, options: { scope: all } } } }",
            "lint.rules.task-evidence.options.scope",
            "no options",
        ),
        (
            "{ rules: { ci-run: { level: warn, options: { scope: [done] } } } }",
            "lint.rules.ci-run.options.scope",
            "verifying",
        ),
        (
            "{ rules: { evidence-stale: { level: warn, options: { max_commits_behind: lots } } } }",
            "lint.rules.evidence-stale.options.max_commits_behind",
            "a whole number",
        ),
        (
            "{ rules: { evidence-stale: { level: warn, options: { surface_scoped: { cel: \"record.nothing\" } } } } }",
            "lint.rules.evidence-stale.options.surface_scoped",
            "record.nothing",
        ),
        (
            "{ rules: { audit-missing: error } }",
            "lint.rules.audit-missing.options.rate",
            "from 0 to 1",
        ),
        (
            "{ rules: { audit-missing: { level: error, options: { rate: 2 } } } }",
            "lint.rules.audit-missing.options.rate",
            "from 0 to 1",
        ),
        (
            "{ rules: { review-rounds: warn } }",
            "lint.rules.review-rounds.options.max_rounds",
            "1 or more",
        ),
    ] {
        let repo = Repo::new();
        repo.write(&format!("lint: {lint}\n"));
        let resolution = PolicyResolution::resolve(repo.dir.path(), &SchemaRegistry::load());
        let [problem] = resolution.lint.problems() else {
            panic!("{lint}: {:?}", resolution.lint.problems());
        };
        assert_eq!(problem.entry, entry, "{lint}");
        assert!(problem.detail.contains(allowed), "{lint}: {problem}");
        assert_eq!(
            problems_in(&format!("lint: {lint}\n")),
            std::slice::from_ref(problem)
        );
        assert!(
            resolution.diagnostics.iter().any(|diagnostic| matches!(
                diagnostic,
                PolicyDiagnostic::InvalidLint(named) if named == problem
            )),
            "{lint}"
        );
    }
    for fixed in FIXED_BRIEF_RULES {
        assert_eq!(
            problems_in(&format!("lint: {{ rules: {{ {fixed}: warn }} }}\n")).len(),
            1,
            "{fixed}"
        );
    }
    // A rule that is off asks nothing, so it needs no option.
    assert_eq!(
        problems_in("lint: { rules: { audit-missing: off, review-rounds: { level: off } } }\n"),
        []
    );
}

#[test]
fn a_written_rule_blocks_on_the_broken_records_it_reads_even_at_off() {
    let of = |policy: &str| {
        let repo = Repo::new();
        repo.write(policy);
        repo.lint()
    };
    for (rule, kinds) in [
        ("open-blocker", &[RecordKind::Finding][..]),
        ("blocker-unverified", &[RecordKind::Finding]),
        ("review-rounds", &[RecordKind::Finding, RecordKind::Review]),
        ("evidence-steps", &[RecordKind::Evidence]),
        ("review-missing", &[]),
    ] {
        let lint = of(&format!("lint: {{ rules: {{ {rule}: off }} }}\n"));
        assert!(lint.is_written(RuleId::parse(rule).unwrap()));
        for kind in RecordKind::ALL {
            assert_eq!(lint.blocks_unread(kind), kinds.contains(&kind), "{rule}");
        }
    }
    let unwritten = of("lint: {}\n");
    assert!(!unwritten.blocks_unread(RecordKind::Finding) && !unwritten.judges_corpus());
    assert!(!of(
        "lint: { rules: { evidence-steps: { level: error, options: { scope: [verifying] } } } }\n"
    )
    .judges_corpus());
    assert!(of("lint: { rules: { evidence-missing: off } }\n").judges_corpus());
}

#[test]
fn only_a_rule_below_its_default_is_lowered() {
    let mut repo = Repo::new();
    repo.approve(
        "lint: { rules: { evidence-missing: off, prose.sentence-length: info, review-missing: error, test-missing: warn } }\n",
        "2026-01-01T00:00:00Z",
    );
    let lowered: Vec<(&str, Level)> = repo
        .lint()
        .lowered()
        .into_iter()
        .map(|(rule, level)| (rule.as_str(), level))
        .collect();
    assert_eq!(
        lowered,
        [
            ("evidence-missing", Level::Off),
            ("prose.sentence-length", Level::Info)
        ]
    );
}

fn gate_policy_violations(repo: &Repo) -> Vec<crate::failure_class::Violation> {
    use crate::context::{GateCheck, GateContext, GateCtx};
    use crate::policy_keys::PolicyKeysCheck;
    let ctx = GateContext::load(
        GateCtx::from_fixture(repo.dir.path()),
        &SchemaRegistry::load(),
        time("2026-01-01T00:00:00Z"),
    )
    .unwrap();
    PolicyKeysCheck.run(&ctx)
}

/// gate.check.11: a non-slug entry in `lint.exclude_lanes` names the value and fails the gate.
#[test]
fn gate_check_11_a_non_slug_exclude_lane_names_the_value_and_fails_the_gate() {
    for bad in ["Not-A-Lane", "A B"] {
        let repo = Repo::new();
        repo.write(&format!("lint: {{ exclude_lanes: [\"{bad}\"] }}\n"));
        let resolution = PolicyResolution::resolve(repo.dir.path(), &SchemaRegistry::load());
        let [problem] = resolution.lint.problems() else {
            panic!("{bad}: {:?}", resolution.lint.problems());
        };
        assert_eq!(problem.entry, "lint.exclude_lanes", "{bad}");
        assert!(problem.detail.contains(bad), "{bad}: {problem}");
        let violations = gate_policy_violations(&repo);
        assert_eq!(violations.len(), 1, "{bad}: {violations:?}");
        assert_eq!(
            violations[0].class,
            crate::failure_class::FailureClass::UncoveredCell
        );
        assert_eq!(violations[0].subject, "lint.exclude_lanes");
        assert!(
            violations[0].detail.contains(bad),
            "{}",
            violations[0].detail
        );
        assert!(!violations[0].is_lint());
    }
}

/// gate.check.18: `review-missing` defaults to verifying+shipped with distinct actor, resolves each option independently, and is off when absent.
#[test]
fn gate_check_18_review_missing_takes_defaults_and_resolves_each_option_independently() {
    use canon_model::records::SubjectStatus;

    let resolve = |policy: &str| {
        let repo = Repo::new();
        repo.write(policy);
        let lint = repo.lint();
        assert_eq!(lint.problems(), &[], "{policy}");
        lint.now(RuleId::REVIEW_MISSING).clone()
    };

    let bare = resolve("lint: { rules: { review-missing: error } }\n");
    assert_eq!(bare.level, Level::Error);
    assert_eq!(
        bare.options,
        Options::ReviewMissing {
            scope: Scope::Statuses(vec![SubjectStatus::Verifying, SubjectStatus::Shipped]),
            distinct_actor: true,
        }
    );

    let scope_only = resolve(
        "lint: { rules: { review-missing: { level: error, options: { scope: [building] } } } }\n",
    );
    assert_eq!(
        scope_only.options,
        Options::ReviewMissing {
            scope: Scope::Statuses(vec![SubjectStatus::Building]),
            distinct_actor: true,
        }
    );

    let actor_only = resolve(
        "lint: { rules: { review-missing: { level: error, options: { distinct_actor: false } } } }\n",
    );
    assert_eq!(
        actor_only.options,
        Options::ReviewMissing {
            scope: Scope::Statuses(vec![SubjectStatus::Verifying, SubjectStatus::Shipped]),
            distinct_actor: false,
        }
    );

    for absent in ["lint: {}\n", ""] {
        assert_eq!(resolve(absent).level, Level::Off, "{absent}");
    }
}

/// gate.check.19: a malformed `review-missing` entry is one violation that names the problem and fails the gate.
#[test]
fn gate_check_19_a_malformed_review_missing_fails_the_gate_instead_of_skipping_review() {
    for (entry, expected_entry, expected_detail) in [
        (
            "{ level: error, options: { scope: [done] } }",
            "lint.rules.review-missing.options.scope",
            "done",
        ),
        (
            "{ level: error, options: { bogus: true } }",
            "lint.rules.review-missing.options.bogus",
            "scope",
        ),
        (
            "null",
            "lint.rules.review-missing",
            "off, hint, info, warn, error",
        ),
        (
            "loud",
            "lint.rules.review-missing",
            "off, hint, info, warn, error",
        ),
    ] {
        let repo = Repo::new();
        repo.write(&format!(
            "lint: {{ rules: {{ review-missing: {entry} }} }}\n"
        ));
        let resolution = PolicyResolution::resolve(repo.dir.path(), &SchemaRegistry::load());
        let [problem] = resolution.lint.problems() else {
            panic!("{entry}: {:?}", resolution.lint.problems());
        };
        assert_eq!(problem.entry, expected_entry, "{entry}");
        assert!(
            problem.detail.contains(expected_detail),
            "{entry}: {problem}"
        );
        let violations = gate_policy_violations(&repo);
        assert_eq!(violations.len(), 1, "{entry}: {violations:?}");
        assert_eq!(
            violations[0].class,
            crate::failure_class::FailureClass::UncoveredCell
        );
        assert_eq!(violations[0].subject, expected_entry);
        assert!(
            violations[0].detail.contains(expected_detail),
            "{entry}: {}",
            violations[0].detail
        );
        assert!(!violations[0].is_lint());
    }
}
