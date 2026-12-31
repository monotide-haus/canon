//! CI-run-based staleness judgment (0.74, `ci-run-stale`):
//! judges passing evidence against the latest default-branch [`CiRunRecord`] instead of
//! `max_commits_behind`. Every caller (`canon gate check`, `canon status`, and server single-record
//! `standing_alone`) funnels through [`evaluate_ci_run_staleness`] via [`crate::staleness::evaluate`].

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use canon_model::{CiRunCase, CiRunRecord, EvidenceAttachment, ReportFormat, ReportOutcome};

use crate::context::GateContext;
use crate::failure_class::{FailureClass, Violation};
use crate::lint::options::DEFAULT_MAX_RUN_AGE_DAYS;
use crate::lint::{At, Level, Options, RuleId};
use crate::scenario_lifecycle::junit_case_packages;
use crate::staleness::{
    GitMemo, GreenCell, StaleCell, Staleness, Unresolvable, first_of, is_unanswered, match_surface,
};

/// Reason tag on the repository-level violation when the latest default-branch `ci_run` is older
/// than `max_run_age_days` after code changed.
pub const CI_RUN_STALE: &str = "ci_run_stale";
/// Reason tag on the repository-level advisory when `ci-run-stale` is enabled before any
/// default-branch `ci_run` exists.
pub const CI_RUN_MISSING: &str = "ci_run_missing";
/// Reason tag on the non-blocking warning when a bound test file changed since the evidence commit
/// while the test still passes in the latest default-branch `ci_run`.
pub const TEST_CHANGED: &str = "test_changed";
/// Reason tag on the non-blocking warning when passing evidence has neither a bound test case nor
/// a declared `surface_ref`.
pub const NO_TEST_CASE: &str = "no_test_case";

/// The latest default-branch [`CiRunRecord`] in `runs`, ordered deterministically by
/// `(at, ci.run, ci.attempt, digest)`. Non-default-branch runs (e.g. PR runs) are ignored.
pub fn latest_default_branch_run(runs: &[CiRunRecord]) -> Option<&CiRunRecord> {
    runs.iter().filter(|run| run.default_branch).max_by(|a, b| {
        (
            a.envelope.at,
            a.ci.run.as_str(),
            a.ci.attempt,
            a.envelope.digest.as_deref(),
        )
            .cmp(&(
                b.envelope.at,
                b.ci.run.as_str(),
                b.ci.attempt,
                b.envelope.digest.as_deref(),
            ))
    })
}

/// What the latest default-branch `ci_run` says of one bound test case.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CaseVerdict {
    Passed,
    Failed(String),
    Skipped(String),
    Missing,
}

/// Pre-indexed lookup over one [`CiRunRecord`]'s cases.
struct CiRunIndex<'a> {
    cases: &'a [CiRunCase],
    has_packages: bool,
    by_pkg_name: HashMap<(&'a str, &'a str), Vec<&'a CiRunCase>>,
    by_pkg_last: HashMap<(&'a str, &'a str), Vec<&'a CiRunCase>>,
    by_name: HashMap<&'a str, Vec<&'a CiRunCase>>,
}

impl<'a> CiRunIndex<'a> {
    fn new(cases: &'a [CiRunCase]) -> Self {
        let mut by_pkg_name: HashMap<(&'a str, &'a str), Vec<&'a CiRunCase>> = HashMap::new();
        let mut by_pkg_last: HashMap<(&'a str, &'a str), Vec<&'a CiRunCase>> = HashMap::new();
        let mut by_name: HashMap<&'a str, Vec<&'a CiRunCase>> = HashMap::new();
        let mut has_packages = false;
        for case in cases {
            by_name.entry(case.name.as_str()).or_default().push(case);
            if let Some(pkg) = case.package.as_deref() {
                has_packages = true;
                by_pkg_name
                    .entry((pkg, case.name.as_str()))
                    .or_default()
                    .push(case);
                by_pkg_last
                    .entry((pkg, last_segment(&case.name)))
                    .or_default()
                    .push(case);
            }
        }
        Self {
            cases,
            has_packages,
            by_pkg_name,
            by_pkg_last,
            by_name,
        }
    }

    fn judge(
        &self,
        case_name: &str,
        packages: Option<&BTreeSet<String>>,
        scenario_id: Option<&str>,
    ) -> CaseVerdict {
        let mut matched: Vec<&CiRunCase> = Vec::new();
        let scoped_pkgs = packages.filter(|p| !p.is_empty());
        if let Some(pkgs) = scoped_pkgs {
            for pkg in pkgs {
                if let Some(exact) = self.by_pkg_name.get(&(pkg.as_str(), case_name)) {
                    matched.extend(exact.iter().copied());
                } else if let Some(by_last) = self
                    .by_pkg_last
                    .get(&(pkg.as_str(), last_segment(case_name)))
                {
                    matched.extend(by_last.iter().copied());
                }
            }
        }
        // Only fall back to package-agnostic matching when either the evidence or the CI run
        // lacks package metadata; otherwise a deleted test in one package must never match an
        // unrelated test with the same name in another package.
        if matched.is_empty() && (scoped_pkgs.is_none() || !self.has_packages) {
            if let Some(exact) = self.by_name.get(case_name) {
                matched.extend(exact.iter().copied());
            } else {
                let suffix = format!("::{case_name}");
                for case in self.cases {
                    let case_has_suffix = case.name.ends_with(&suffix);
                    let qualified_match = case_name
                        .strip_suffix(&format!("::{}", case.name))
                        .is_some_and(|prefix| {
                            case.package.is_none() && case.classname.is_none()
                                || case.package.as_deref() == Some(prefix)
                                || case.classname.as_deref().is_some_and(|c| {
                                    c == prefix
                                        || c.starts_with(&format!("{prefix}::"))
                                        || c.ends_with(&format!("::{prefix}"))
                                })
                        });
                    if case_has_suffix || qualified_match {
                        matched.push(case);
                    }
                }
            }
        }
        // Renamed-test fallback: if the original case name is gone, accept a case in the run that
        // carries the scenario id token (dotted or underscored).
        if matched.is_empty()
            && let Some(sid) = scenario_id
        {
            for case in self.cases {
                if case_carries_scenario_id(case, sid) {
                    matched.push(case);
                }
            }
        }
        classify(&matched)
    }
}

fn classify(matched: &[&CiRunCase]) -> CaseVerdict {
    if matched.is_empty() {
        return CaseVerdict::Missing;
    }
    if let Some(failed) = matched.iter().find(|c| c.outcome == ReportOutcome::Failed) {
        return CaseVerdict::Failed(failed.name.clone());
    }
    if let Some(skipped) = matched.iter().find(|c| c.outcome == ReportOutcome::Skipped) {
        return CaseVerdict::Skipped(skipped.name.clone());
    }
    CaseVerdict::Passed
}

fn last_segment(name: &str) -> &str {
    let trimmed = name.trim_end_matches("()");
    trimmed.rsplit("::").next().unwrap_or(trimmed)
}

fn case_carries_scenario_id(case: &CiRunCase, scenario_id: &str) -> bool {
    let underscored = scenario_id.replace(['.', '-'], "_");
    let has_token = |haystack: &str| {
        contains_bounded_token(haystack, scenario_id)
            || contains_bounded_token(haystack, &underscored)
    };
    case.classname.as_deref().is_some_and(has_token) || has_token(&case.name)
}

fn contains_bounded_token(haystack: &str, token: &str) -> bool {
    if token.is_empty() || haystack.len() < token.len() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(token) {
        let abs = start + pos;
        let end = abs + token.len();
        let left_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn max_run_age_days(ctx: &GateContext) -> u32 {
    match &ctx.policy.lint.now(RuleId::CI_RUN_STALE).options {
        Options::CiRunStale { max_run_age_days } => *max_run_age_days,
        _ => DEFAULT_MAX_RUN_AGE_DAYS,
    }
}

fn advisory_level(ctx: &GateContext) -> Level {
    match ctx.policy.lint.now(RuleId::CI_RUN_STALE).level {
        Level::Error | Level::Warn => Level::Warn,
        other => other,
    }
}

/// Evaluate `cells` using the latest default-branch [`CiRunRecord`] instead of
/// `max_commits_behind`.
pub(crate) fn evaluate_ci_run_staleness(
    ctx: &GateContext,
    cells: &[GreenCell],
    code_tree: Option<&str>,
    memo: &mut GitMemo,
) -> Staleness {
    let repo = &ctx.ctx.repo;
    let mut violations = Vec::new();
    let mut stale = Vec::new();
    let warn_level = advisory_level(ctx);

    let Some(run) = latest_default_branch_run(&ctx.ci_runs) else {
        violations.push(
            Violation::new(
                FailureClass::StaleEvidence,
                "ci_run",
                "no default-branch ci_run recorded yet; record one with `canon ci-runs add --from-ci --report junit:<path>`",
            )
            .with_reason(CI_RUN_MISSING)
            .lint(RuleId::CI_RUN_STALE, warn_level),
        );
        return finalize(violations, stale);
    };

    // Repo-level run age check: stale only when code changed after the run AND age exceeds
    // `max_run_age_days` (UTC whole-day boundary, aligned with server kept-answer day rollover).
    let age_days = ctx
        .now
        .date_naive()
        .signed_duration_since(run.envelope.at.date_naive())
        .num_days();
    let limit_days = max_run_age_days(ctx);
    let code_changed = match (run.code_tree.as_deref(), code_tree) {
        (Some(run_tree), Some(cur_tree)) => run_tree != cur_tree,
        _ => memo
            .changed_files_since(repo, run.commit.as_str())
            .is_some_and(|files| {
                files
                    .iter()
                    .any(|path| !path.starts_with(".canon/") && path != ".canon")
            }),
    };
    if code_changed && age_days > i64::from(limit_days) {
        let level = ctx.lint(
            RuleId::CI_RUN_STALE,
            || At::Now,
            "ci_run",
            |settings| {
                let days = match &settings.rule(RuleId::CI_RUN_STALE).options {
                    Options::CiRunStale { max_run_age_days } => *max_run_age_days,
                    _ => DEFAULT_MAX_RUN_AGE_DAYS,
                };
                age_days > i64::from(days)
            },
        );
        let violation = Violation::new(
            FailureClass::StaleEvidence,
            "ci_run",
            format!(
                "latest default-branch ci_run `{}` ({}) is {age_days} day(s) old after code changed (max_run_age_days={limit_days})",
                run.ci.run, run.commit
            ),
        )
        .with_reason(CI_RUN_STALE);
        violations.push(match level {
            Some(level) => violation.lint(RuleId::CI_RUN_STALE, level),
            None => violation,
        });
    }

    let index = CiRunIndex::new(&run.cases);
    let mut report_pkg_cache: HashMap<(String, String), Option<BTreeSet<String>>> = HashMap::new();
    let rule_since = RuleId::CI_RUN_STALE.spec().since_time();

    for cell in cells {
        let bound_cases: Vec<(&EvidenceAttachment, &str)> = cell
            .attachments
            .iter()
            .filter_map(|att| att.case.as_deref().map(|case| (att, case)))
            .collect();

        if bound_cases.is_empty() {
            judge_non_test_cell(
                ctx,
                repo,
                cell,
                code_tree,
                memo,
                &mut violations,
                &mut stale,
            );
            continue;
        }

        let mut reasons = Vec::new();
        for (att, case_name) in &bound_cases {
            let pkgs = if att.format == Some(ReportFormat::Junit) {
                let key = (att.sha256.clone(), (*case_name).to_string());
                report_pkg_cache
                    .entry(key)
                    .or_insert_with(|| junit_case_packages(repo, att, case_name))
                    .as_ref()
            } else {
                None
            };
            match index.judge(case_name, pkgs, cell.scenario_id.as_deref()) {
                CaseVerdict::Passed => {}
                CaseVerdict::Failed(name) => {
                    reasons.push(format!(
                        "bound test `{name}` failed in latest default-branch ci_run `{}`",
                        run.ci.run
                    ));
                }
                CaseVerdict::Skipped(name) => {
                    reasons.push(format!(
                        "bound test `{name}` was skipped in latest default-branch ci_run `{}`",
                        run.ci.run
                    ));
                }
                CaseVerdict::Missing => {
                    reasons.push(format!(
                        "bound test `{case_name}` was not found in latest default-branch ci_run `{}`",
                        run.ci.run
                    ));
                }
            }
        }

        if !reasons.is_empty() {
            let detail = reasons.join("; ");
            let level = ctx.lint(
                RuleId::CI_RUN_STALE,
                || At::Record(run.envelope.at),
                &cell.subject,
                |_| true,
            );
            if let (Some(level), Some(sha)) = (level.filter(|_| cell.scenario), &cell.evidence_sha)
            {
                stale.push(StaleCell {
                    scenario: cell.subject.clone(),
                    project: cell.project.clone(),
                    commit: sha.clone(),
                    surface: Vec::new(),
                    behind: None,
                    ci_run: Some(detail.clone()),
                    level,
                });
            }
            let violation =
                Violation::new(FailureClass::StaleEvidence, cell.subject.clone(), detail);
            violations.push(match level {
                Some(level) => violation.lint(RuleId::CI_RUN_STALE, level),
                None => violation,
            });
            continue;
        }

        // All bound tests passed: emit non-blocking `test_changed` advisory if a bound test file
        // changed since the evidence commit (only for evidence on/after the rule's start day).
        let after_since = rule_since.is_none_or(|since| cell.at >= since);
        if after_since && let Some(sha) = cell.asks_about(code_tree) {
            let test_files: Vec<&str> = bound_cases
                .iter()
                .filter_map(|(att, _)| att.test_file.as_deref())
                .collect();
            if !test_files.is_empty()
                && let Some(changed) = memo.changed_files_since(repo, sha.as_str())
            {
                let moved: Vec<&str> = test_files
                    .into_iter()
                    .filter(|file| changed.iter().any(|c| c == file))
                    .collect();
                if !moved.is_empty() {
                    violations.push(
                                Violation::new(
                                    FailureClass::StaleEvidence,
                                    cell.subject.clone(),
                                    format!(
                                        "bound test file {} changed since {sha} while test still passes in ci_run `{}`",
                                        first_of(&moved),
                                        run.ci.run
                                    ),
                                )
                                .with_reason(TEST_CHANGED)
                                .lint(RuleId::CI_RUN_STALE, warn_level),
                            );
                }
            }
        }
    }

    finalize(violations, stale)
}

fn judge_non_test_cell(
    ctx: &GateContext,
    repo: &Path,
    cell: &GreenCell,
    code_tree: Option<&str>,
    memo: &mut GitMemo,
    violations: &mut Vec<Violation>,
    stale: &mut Vec<StaleCell>,
) {
    if cell.surface_ref.is_empty() {
        violations.push(
            Violation::new(
                FailureClass::StaleEvidence,
                cell.subject.clone(),
                "passing evidence has no bound test case and no surface_ref; declare --surface-ref or bind a test report",
            )
            .with_reason(NO_TEST_CASE)
            .lint(RuleId::CI_RUN_STALE, advisory_level(ctx)),
        );
        return;
    }
    let Some(sha) = cell.asks_about(code_tree) else {
        return;
    };
    let Some(changed) = memo.changed_files_since(repo, sha.as_str()) else {
        return;
    };
    let matched = match_surface(&cell.surface_ref, changed);
    if matched.paths.is_empty() {
        return;
    }
    let level = ctx.lint(
        RuleId::CI_RUN_STALE,
        || At::Record(cell.at),
        &cell.subject,
        |_| true,
    );
    let surface: Vec<String> = matched.paths.iter().map(|s| (*s).to_string()).collect();
    if let Some(level) = level.filter(|_| cell.scenario) {
        stale.push(StaleCell {
            scenario: cell.subject.clone(),
            project: cell.project.clone(),
            commit: sha.clone(),
            surface,
            behind: None,
            ci_run: None,
            level,
        });
    }
    let violation = Violation::new(
        FailureClass::StaleEvidence,
        cell.subject.clone(),
        format!(
            "a declared surface changed since {sha}: {} declared surface ref(s) matched {} changed path(s) — declared {}; changed {}",
            matched.declared.len(),
            matched.paths.len(),
            first_of(&matched.declared),
            first_of(&matched.paths)
        ),
    );
    violations.push(match level {
        Some(level) => violation.lint(RuleId::CI_RUN_STALE, level),
        None => violation,
    });
}

fn finalize(mut violations: Vec<Violation>, stale: Vec<StaleCell>) -> Staleness {
    let place = |violation: &Violation| match violation.level() {
        _ if is_unanswered(violation) => 0,
        Some(level) if level.blocks() => 1,
        Some(_) => 2,
        None => 3,
    };
    violations.sort_by_key(place);
    let up_to = |last: u8| violations.partition_point(|violation| place(violation) <= last);
    let (unanswered, blocking, told) = (up_to(0), up_to(1), up_to(2));
    Staleness::from_parts(
        violations,
        unanswered,
        blocking,
        told,
        Unresolvable::none(),
        stale,
    )
}

#[cfg(test)]
mod tests {
    use canon_model::{
        Actor, CiReport, CiRun, Envelope, EvidenceRecord, EvidenceVerdict, ProjectId, RawRecord,
        RecordKind, RoleId, ScenarioId, Sha,
    };
    use canon_policy::SchemaRegistry;
    use canon_store::git::GitCall;
    use canon_store::git_tier::GitTier;
    use canon_store::tier::{RawWrite, Tier as _};
    use chrono::{DateTime, Duration, Utc};
    use tempfile::TempDir;

    use super::*;
    use crate::context::GateCtx;
    use crate::staleness::{Standing, compute, looked};

    fn git(repo: &Path, args: &[&str]) -> String {
        GitCall::new(repo)
            .args(args)
            .run()
            .unwrap_or_else(|e| panic!("git {args:?} failed: {e}"))
            .stdout_trimmed()
    }

    fn init_repo() -> TempDir {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.email", "test@example.com"]);
        git(dir.path(), &["config", "user.name", "test"]);
        dir
    }

    fn commit_file(repo: &Path, rel: &str, body: &str, msg: &str) -> String {
        let path = repo.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, body).unwrap();
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", msg]);
        git(repo, &["rev-parse", "HEAD"])
    }

    fn write_policy(repo: &Path, yaml: &str) {
        let dir = repo.join(".canon");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("policy.yaml"), yaml).unwrap();
        let approved_at = Utc::now() - Duration::hours(4);
        let next =
            crate::lint::next_history(yaml, crate::lint::Before::Never, approved_at).unwrap();
        let approval = canon_model::files::approval::PolicyApproval {
            format: Some(2),
            policy_digest: crate::lint::policy_digest(yaml.as_bytes()),
            approved_by: "owner".to_string(),
            approved_at: approved_at.to_rfc3339(),
            meaning: None,
            note: None,
            relay: None,
            on_behalf_of: None,
            quoted_from: None,
            operation_id: None,
            history: next.steps,
        };
        std::fs::write(
            dir.join("policy.approval.json"),
            serde_json::to_string(&approval).unwrap(),
        )
        .unwrap();
    }

    fn write_evidence(
        repo: &Path,
        scenario: &str,
        sha: &str,
        at: DateTime<Utc>,
        attachments: Vec<EvidenceAttachment>,
        surface_ref: Vec<String>,
    ) -> EvidenceRecord {
        let tier = GitTier::new(repo.join(".canon/ledger"));
        let mut record = EvidenceRecord::new(
            Envelope::current(
                RecordKind::Evidence,
                at,
                Actor::new("impl-1", RoleId::parse("implementer").unwrap()),
            ),
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("root").unwrap())
        .with_evidence_sha(Sha::parse(sha).unwrap())
        .with_code("tree-old", false)
        .with_attachments(attachments)
        .with_surface_ref(surface_ref);
        let mut value = serde_json::to_value(&record).unwrap();
        let digest = canon_model::record_jcs_digest(&value).unwrap();
        value["digest"] = serde_json::Value::String(digest.clone());
        record.envelope.digest = Some(digest);
        tier.write(&RawWrite(RawRecord(value))).unwrap();
        record
    }

    fn write_ci_run(
        repo: &Path,
        run_id: &str,
        commit: &str,
        at: DateTime<Utc>,
        default_branch: bool,
        code_tree: Option<&str>,
        cases: Vec<CiRunCase>,
    ) {
        let tier = GitTier::new(repo.join(".canon/ledger"));
        let passed = cases
            .iter()
            .filter(|c| c.outcome == ReportOutcome::Passed)
            .count() as u64;
        let failed = cases
            .iter()
            .filter(|c| c.outcome == ReportOutcome::Failed)
            .count() as u64;
        let skipped = cases
            .iter()
            .filter(|c| c.outcome == ReportOutcome::Skipped)
            .count() as u64;
        let record = CiRunRecord {
            envelope: Envelope::current(
                RecordKind::CiRun,
                at,
                Actor::new("ci-bot", RoleId::parse("implementer").unwrap()),
            ),
            ci: CiRun {
                provider: "github-actions".to_string(),
                run: run_id.to_string(),
                attempt: 1,
                url: format!("https://github.com/org/repo/actions/runs/{run_id}/attempts/1"),
                repository: "org/repo".to_string(),
                sha: commit.to_string(),
                workflow: Some("Test".to_string()),
                job: Some("record".to_string()),
                reports: vec![CiReport {
                    path: "junit.xml".to_string(),
                    sha256: "a".repeat(64),
                    format: ReportFormat::Junit,
                    passed,
                    failed,
                    skipped,
                }],
            },
            commit: Sha::parse(commit).unwrap(),
            code_tree: code_tree.map(str::to_string),
            default_branch,
            cases,
        };
        let mut value = serde_json::to_value(&record).unwrap();
        let digest = canon_model::record_jcs_digest(&value).unwrap();
        value["digest"] = serde_json::Value::String(digest);
        tier.write(&RawWrite(RawRecord(value))).unwrap();
    }

    fn bound_case(case: &str, test_file: Option<&str>) -> EvidenceAttachment {
        EvidenceAttachment {
            path: "junit.xml".to_string(),
            sha256: "b".repeat(64),
            format: Some(ReportFormat::Junit),
            case: Some(case.to_string()),
            outcome: Some(ReportOutcome::Passed),
            test_file: test_file.map(str::to_string),
            test_symbol: None,
        }
    }

    fn load_ctx(repo: &Path, now: DateTime<Utc>, code_tree: Option<&str>) -> GateContext {
        let registry = SchemaRegistry::load();
        let mut ctx = GateContext::load(GateCtx::from_repo(repo), &registry, now).unwrap();
        ctx.code_tree = code_tree.map(str::to_string);
        ctx
    }

    #[test]
    fn passing_in_latest_ci_run_stays_fresh_past_max_commits_behind() {
        let dir = init_repo();
        let now = Utc::now();
        let base = commit_file(dir.path(), "src/a.rs", "fn a() {}\n", "c0");
        // Advance 6 commits past a strict max_commits_behind: 2 ceiling.
        let mut head = base.clone();
        for i in 1..=6 {
            head = commit_file(
                dir.path(),
                "src/a.rs",
                &format!("fn a() {{ /* {i} */ }}\n"),
                &format!("c{i}"),
            );
        }
        write_policy(
            dir.path(),
            "lint:\n  rules:\n    evidence-stale: { level: error, options: { max_commits_behind: 2 } }\n    ci-run-stale: error\n",
        );
        let ev = write_evidence(
            dir.path(),
            "gate.stale.01",
            &base,
            now - Duration::days(2),
            vec![bound_case("gate_stale_01_works", None)],
            Vec::new(),
        );
        write_ci_run(
            dir.path(),
            "100",
            &head,
            now - Duration::hours(1),
            true,
            Some("tree-now"),
            vec![CiRunCase {
                package: Some("canon-gate".to_string()),
                name: "gate_stale_01_works".to_string(),
                classname: Some("canon-gate::staleness".to_string()),
                outcome: ReportOutcome::Passed,
            }],
        );

        let ctx = load_ctx(dir.path(), now, Some("tree-now"));
        let res = compute(&ctx);
        assert_eq!(res.blocking, 0, "expected 0 blocking: {:?}", res.violations);
        assert_eq!(res.told, 0, "expected 0 told: {:?}", res.violations);
        assert_eq!(ctx.standing_alone(&ev, Some("tree-now")), Standing::Current);
        let (_, cells) = looked(&ctx, || Some("tree-now".to_string()), true);
        assert!(cells.is_empty());
    }

    #[test]
    fn failed_skipped_missing_and_pr_runs_are_judged_accurately() {
        let dir = init_repo();
        let now = Utc::now();
        let base = commit_file(dir.path(), "src/a.rs", "fn a() {}\n", "c0");
        let head = commit_file(dir.path(), "src/a.rs", "fn a() { 1 }\n", "c1");
        write_policy(dir.path(), "lint:\n  rules:\n    ci-run-stale: error\n");

        let ev_fail = write_evidence(
            dir.path(),
            "gate.stale.02",
            &base,
            now - Duration::hours(5),
            vec![bound_case("test_failing", None)],
            Vec::new(),
        );
        write_evidence(
            dir.path(),
            "gate.stale.03",
            &base,
            now - Duration::hours(5),
            vec![bound_case("test_skipped", None)],
            Vec::new(),
        );
        write_evidence(
            dir.path(),
            "gate.stale.04",
            &base,
            now - Duration::hours(5),
            vec![bound_case("test_missing", None)],
            Vec::new(),
        );
        // Renamed test: case name changed, but scenario id appears in latest run's passing test.
        write_evidence(
            dir.path(),
            "gate.stale.05",
            &base,
            now - Duration::hours(5),
            vec![bound_case("old_name_gone", None)],
            Vec::new(),
        );

        // Default-branch run
        write_ci_run(
            dir.path(),
            "200",
            &head,
            now - Duration::hours(2),
            true,
            Some("tree-now"),
            vec![
                CiRunCase {
                    package: Some("pkg".to_string()),
                    name: "test_failing".to_string(),
                    classname: Some("pkg::t".to_string()),
                    outcome: ReportOutcome::Failed,
                },
                CiRunCase {
                    package: Some("pkg".to_string()),
                    name: "test_skipped".to_string(),
                    classname: Some("pkg::t".to_string()),
                    outcome: ReportOutcome::Skipped,
                },
                CiRunCase {
                    package: Some("pkg".to_string()),
                    name: "gate_stale_05_renamed_test".to_string(),
                    classname: Some("pkg::t".to_string()),
                    outcome: ReportOutcome::Passed,
                },
            ],
        );
        // Newer PR run with everything passing must be IGNORED!
        write_ci_run(
            dir.path(),
            "201",
            &head,
            now - Duration::hours(1),
            false,
            Some("tree-now"),
            vec![
                CiRunCase {
                    package: Some("pkg".to_string()),
                    name: "test_failing".to_string(),
                    classname: None,
                    outcome: ReportOutcome::Passed,
                },
                CiRunCase {
                    package: Some("pkg".to_string()),
                    name: "test_skipped".to_string(),
                    classname: None,
                    outcome: ReportOutcome::Passed,
                },
                CiRunCase {
                    package: Some("pkg".to_string()),
                    name: "test_missing".to_string(),
                    classname: None,
                    outcome: ReportOutcome::Passed,
                },
            ],
        );

        let ctx = load_ctx(dir.path(), now, Some("tree-now"));
        let res = compute(&ctx);
        assert_eq!(res.blocking, 3, "violations: {:?}", res.violations);
        let subjects: BTreeSet<&str> = res.violations.iter().map(|v| v.subject.as_str()).collect();
        assert!(subjects.contains("gate.stale.02"));
        assert!(subjects.contains("gate.stale.03"));
        assert!(subjects.contains("gate.stale.04"));
        assert!(!subjects.contains("gate.stale.05"));
        assert_eq!(
            ctx.standing_alone(&ev_fail, Some("tree-now")),
            Standing::Stale
        );
    }

    #[test]
    fn run_age_missing_run_non_test_and_test_changed_follow_policy_levels() {
        let dir = init_repo();
        let now = Utc::now();
        let base = commit_file(dir.path(), "src/a.rs", "fn a() {}\n", "c0");
        commit_file(dir.path(), "tests/t.rs", "fn t() {}\n", "c1");
        let head = commit_file(
            dir.path(),
            "tests/t.rs",
            "fn t() { assert!(true); }\n",
            "c2",
        );

        // 1. Explicit ci-run-stale with NO ci_run yet -> single non-blocking advisory, 0 blocking.
        write_policy(dir.path(), "lint:\n  rules:\n    ci-run-stale: error\n");
        write_evidence(
            dir.path(),
            "gate.stale.10",
            &base,
            now - Duration::hours(1),
            vec![bound_case("t", Some("tests/t.rs"))],
            Vec::new(),
        );
        let ctx_none = load_ctx(dir.path(), now, Some("tree-now"));
        let res_none = compute(&ctx_none);
        assert_eq!(res_none.blocking, 0);
        assert_eq!(res_none.told, 1);
        assert_eq!(
            res_none.violations[0].reason.as_deref(),
            Some(CI_RUN_MISSING)
        );

        // 2. Old ci_run (> 7 days) + code changed -> repo-level ci_run_stale; test_changed warn;
        //    non-test without surface_ref -> non-blocking warn; non-test with changed surface_ref -> stale.
        write_evidence(
            dir.path(),
            "gate.stale.11",
            &base,
            now - Duration::hours(1),
            Vec::new(),
            Vec::new(),
        );
        write_evidence(
            dir.path(),
            "gate.stale.12",
            &base,
            now - Duration::hours(1),
            Vec::new(),
            vec!["tests/t.rs".to_string()],
        );
        write_ci_run(
            dir.path(),
            "300",
            &head,
            now - Duration::days(9),
            true,
            Some("tree-prev"),
            vec![CiRunCase {
                package: None,
                name: "t".to_string(),
                classname: None,
                outcome: ReportOutcome::Passed,
            }],
        );
        // Under default warn level, nothing blocks.
        write_policy(
            dir.path(),
            "lint:\n  rules:\n    ci-run-stale: { level: warn, options: { max_run_age_days: 7 } }\n",
        );
        let ctx_warn = load_ctx(dir.path(), now, Some("tree-now"));
        let res_warn = compute(&ctx_warn);
        assert_eq!(
            res_warn.blocking, 0,
            "warn must not block: {:?}",
            res_warn.violations
        );
        assert!(
            res_warn
                .violations
                .iter()
                .any(|v| v.reason.as_deref() == Some(CI_RUN_STALE))
        );
        assert!(
            res_warn
                .violations
                .iter()
                .any(|v| v.reason.as_deref() == Some(NO_TEST_CASE))
        );

        // Under error level, ci_run_stale and changed surface_ref block, while no_test_case and test_changed stay warn.
        write_policy(
            dir.path(),
            "lint:\n  rules:\n    ci-run-stale: { level: error, options: { max_run_age_days: 7 } }\n",
        );
        let ctx_err = load_ctx(dir.path(), now, Some("tree-now"));
        let res_err = compute(&ctx_err);
        assert_eq!(
            res_err.blocking, 2,
            "expected ci_run_stale + gate.stale.12: {:?}",
            res_err.violations
        );
        assert!(
            res_err.violations[..res_err.blocking]
                .iter()
                .any(|v| v.reason.as_deref() == Some(CI_RUN_STALE))
        );
        assert!(
            res_err.violations[..res_err.blocking]
                .iter()
                .any(|v| v.subject == "gate.stale.12")
        );
        assert!(
            res_err.violations[res_err.blocking..]
                .iter()
                .any(|v| v.reason.as_deref() == Some(NO_TEST_CASE))
        );
    }

    #[test]
    fn cross_package_name_collision_does_not_mask_missing_test_and_populates_stale_cell() {
        let dir = init_repo();
        let now = Utc::now();
        let base = commit_file(dir.path(), "src/a.rs", "fn a() {}\n", "c0");
        let head = commit_file(dir.path(), "src/a.rs", "fn a() { 1 }\n", "c1");
        write_policy(dir.path(), "lint:\n  rules:\n    ci-run-stale: error\n");

        // Evidence bound to crate-a::works.
        write_evidence(
            dir.path(),
            "gate.stale.20",
            &base,
            now - Duration::hours(2),
            vec![bound_case("crate-a::works", None)],
            Vec::new(),
        );
        // CI run has ONLY crate-b::works passing; crate-a::works was deleted.
        write_ci_run(
            dir.path(),
            "400",
            &head,
            now - Duration::hours(1),
            true,
            Some("tree-now"),
            vec![CiRunCase {
                package: Some("crate-b".to_string()),
                name: "works".to_string(),
                classname: Some("crate-b::tests".to_string()),
                outcome: ReportOutcome::Passed,
            }],
        );

        let ctx = load_ctx(dir.path(), now, Some("tree-now"));
        let res = compute(&ctx);
        let (_, cells) = looked(&ctx, || Some("tree-now".to_string()), true);
        assert_eq!(
            res.blocking, 1,
            "cross-package collision must not pass: {:?}",
            res.violations
        );
        assert_eq!(res.violations[0].subject, "gate.stale.20");
        assert!(
            res.violations[0].detail.contains("was not found"),
            "unexpected detail: {}",
            res.violations[0].detail
        );
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].scenario, "gate.stale.20");
        assert!(
            cells[0]
                .ci_run
                .as_deref()
                .is_some_and(|d| d.contains("was not found")),
            "expected ci_run detail on StaleCell: {:?}",
            cells[0]
        );
    }

    #[test]
    fn unwritten_ci_run_stale_keeps_legacy_evidence_stale_error_active() {
        let dir = init_repo();
        let now = Utc::now();
        let base = commit_file(dir.path(), "src/a.rs", "fn a() {}\n", "c0");
        let mut head = base.clone();
        for i in 1..=4 {
            head = commit_file(
                dir.path(),
                "src/a.rs",
                &format!("fn a() {{ /* {i} */ }}\n"),
                &format!("c{i}"),
            );
        }
        // Policy writes ONLY evidence-stale: error (does NOT opt into ci-run-stale).
        write_policy(
            dir.path(),
            "lint:\n  rules:\n    evidence-stale: { level: error, options: { max_commits_behind: 2 } }\n",
        );
        write_evidence(
            dir.path(),
            "gate.stale.21",
            &base,
            now - Duration::hours(2),
            vec![bound_case("gate_stale_21", None)],
            Vec::new(),
        );
        write_ci_run(
            dir.path(),
            "401",
            &head,
            now - Duration::hours(1),
            true,
            Some("tree-now"),
            vec![CiRunCase {
                package: Some("pkg".to_string()),
                name: "gate_stale_21".to_string(),
                classname: None,
                outcome: ReportOutcome::Passed,
            }],
        );

        let ctx = load_ctx(dir.path(), now, Some("tree-now"));
        let res = compute(&ctx);
        assert_eq!(
            res.blocking, 1,
            "legacy evidence-stale: error must still block when ci-run-stale is unwritten: {:?}",
            res.violations
        );
    }

    #[test]
    fn risk_approval_check_accepts_passing_evidence_with_non_blocking_ci_advisory() {
        let dir = init_repo();
        let now = Utc::now();
        let base = commit_file(dir.path(), "tests/t.rs", "fn t() {}\n", "c0");
        let head = commit_file(dir.path(), "tests/t.rs", "fn t() { 1 }\n", "c1");
        write_policy(dir.path(), "lint:\n  rules:\n    ci-run-stale: error\n");
        write_evidence(
            dir.path(),
            "gate.stale.22",
            &base,
            now - Duration::hours(2),
            vec![bound_case("t", Some("tests/t.rs"))],
            Vec::new(),
        );
        write_ci_run(
            dir.path(),
            "402",
            &head,
            now - Duration::hours(1),
            true,
            Some("tree-now"),
            vec![CiRunCase {
                package: None,
                name: "t".to_string(),
                classname: None,
                outcome: ReportOutcome::Passed,
            }],
        );

        let ctx = load_ctx(dir.path(), now, Some("tree-now"));
        let res = compute(&ctx);
        let (_, cells) = looked(&ctx, || Some("tree-now".to_string()), true);
        assert_eq!(
            res.blocking, 0,
            "test_changed must be non-blocking: {:?}",
            res.violations
        );
        assert!(
            res.violations
                .iter()
                .any(|v| v.reason.as_deref() == Some(TEST_CHANGED))
        );
        assert!(
            cells.is_empty(),
            "non-blocking test_changed must not mark StaleCell: {cells:?}"
        );
    }
}
