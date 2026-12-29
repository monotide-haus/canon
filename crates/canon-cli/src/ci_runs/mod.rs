//! `canon ci-runs add`: record one complete CI test suite run as a single `ci_run` record.

use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

use canon_model::{
    Actor, CiReport, CiRun, CiRunRecord, Envelope, RawRecord, RecordKind, ReportOutcome,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::{RawWrite, Tier as _};

use crate::cli::ci_runs::CiRunsAddArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::evidence_attach::{read_batch, BatchRequest, BindError, BindKind};
use crate::reports::Report;

/// JSON output of `canon ci-runs add`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CiRunsAddReport {
    pub provider: String,
    pub run: String,
    pub attempt: u64,
    pub commit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_tree: Option<String>,
    pub default_branch: bool,
    pub reports: Vec<CiReport>,
    pub cases: usize,
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub archived: usize,
    pub location: String,
}

impl Report for CiRunsAddReport {}

/// Record one complete CI run from one or more test reports (`--report`).
pub fn run_add(args: &CiRunsAddArgs) -> u8 {
    let operation = "canon ci-runs add";
    let repo = crate::context::resolve_repo_root(&args.repo);

    let ctx = match crate::gate::checked_ctx(&repo) {
        Ok(ctx) => ctx,
        Err(error) => return error.emit(operation, args.json),
    };

    let commit = match crate::git_rev::bind(&repo, &args.rev.rev) {
        Ok(commit) => commit,
        Err(error) => return error.emit(operation, args.json),
    };

    let ci_env = if args.from_ci {
        let env = match crate::ci_env::read(|name| std::env::var(name).ok()) {
            Ok(env) => env,
            Err(error) => return error.emit(operation, args.json),
        };
        if env.is_pull_request() {
            let event = env.event_name().unwrap_or("pull_request");
            return crate::cli_error::refused(
                "CI_RUN_PR_CONFLICT",
                format!(
                    "`canon ci-runs add --from-ci` refuses pull-request event `{event}`; record full default-branch runs only; no record is written"
                ),
            )
            .hint(atip::Hint::text(
                "run `canon ci-runs add --from-ci` from the default branch push or scheduled full-suite workflow, not a pull-request job",
            ))
            .emit(operation, args.json);
        }
        if commit.sha.as_str() != env.sha() {
            return crate::cli_error::refused(
                "CI_WORKTREE_CONFLICT",
                format!(
                    "--from-ci saw GITHUB_SHA `{}` while the checkout commit is `{}`; no record is written",
                    env.sha(),
                    commit.sha.as_str()
                ),
            )
            .hint(atip::Hint::text(
                "check out the commit named by GITHUB_SHA before running `canon ci-runs add --from-ci`",
            ))
            .emit(operation, args.json);
        }
        if commit.worktree_dirty {
            return crate::cli_error::refused(
                "CI_WORKTREE_CONFLICT",
                "--from-ci records the work tree the tests ran in, and its code differs from HEAD's: a CI record of code no commit holds can never be told current; no record is written",
            )
            .hint(atip::Hint::text(format!(
                "the usual cause is a report file git does not ignore: {}list it in `code.exclude` of {}, and record again on a clean checkout",
                crate::served::or("write the report to a gitignored directory or under .canon/, or ", ""),
                crate::served::place("canon.yaml", "canon.yaml")
            )))
            .emit(operation, args.json);
        }
        Some(env)
    } else {
        None
    };

    let read = match read_batch(&BatchRequest {
        repo: &repo,
        scoped_artifacts: &[],
        reports: &args.reports,
        verdict: None,
        max_bytes: args
            .max_artifact_mib
            .saturating_mul(canon_gate::artifact_store::MIB),
    }) {
        Ok(read) => read,
        Err(error) => return bind_refusal(&error).emit(operation, args.json),
    };

    let (reports, cases) = read.reports_and_cases();
    let passed = cases
        .iter()
        .filter(|c| c.outcome == ReportOutcome::Passed)
        .count();
    let failed = cases
        .iter()
        .filter(|c| c.outcome == ReportOutcome::Failed)
        .count();
    let skipped = cases
        .iter()
        .filter(|c| c.outcome == ReportOutcome::Skipped)
        .count();

    let ci = if let Some(env) = ci_env {
        env.into_run(reports.clone())
    } else {
        let repo_name = repo
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("local")
            .to_string();
        let run_id = ulid::Ulid::new().to_string();
        CiRun {
            provider: "local".to_string(),
            run: run_id,
            attempt: 1,
            url: format!("local://{}", commit.sha.as_str()),
            repository: repo_name,
            sha: commit.sha.as_str().to_string(),
            workflow: None,
            job: None,
            reports: reports.clone(),
        }
    };

    let actor = Actor::new_unattributed(&args.actor_id);
    let authority = crate::authority::for_policy(&repo);
    let record = CiRunRecord {
        envelope: Envelope::current(RecordKind::CiRun, Utc::now(), actor).with_authority(authority),
        ci: ci.clone(),
        commit: commit.sha.clone(),
        code_tree: Some(commit.code_tree.clone()),
        default_branch: !args.non_default_branch,
        cases,
    };

    let value = match serde_json::to_value(&record) {
        Ok(value) => value,
        Err(error) => {
            return crate::cli_error::failed("SERIALIZE_FAILED", error.to_string())
                .emit(operation, args.json);
        }
    };

    let tier = GitTier::new(&ctx.ledger_root);
    let receipt = match tier.write(&RawWrite(RawRecord(value))) {
        Ok(receipt) => receipt,
        Err(error) => {
            return crate::cli_error::failed("WRITE_FAILED", error.to_string())
                .emit(operation, args.json);
        }
    };

    let keep = usize::try_from(args.keep).unwrap_or(usize::MAX);
    let archived = match tier.retain_latest(RecordKind::CiRun, keep) {
        Ok(archived) => archived,
        Err(error) => {
            return crate::cli_error::failed("WRITE_FAILED", error.to_string())
                .emit(operation, args.json);
        }
    };
    crate::record_scope::wrote(&ctx.ledger_root, RecordKind::CiRun);

    let report = CiRunsAddReport {
        provider: ci.provider,
        run: ci.run,
        attempt: ci.attempt,
        commit: commit.sha.as_str().to_string(),
        code_tree: Some(commit.code_tree),
        default_branch: !args.non_default_branch,
        reports,
        cases: record.cases.len(),
        passed,
        failed,
        skipped,
        archived,
        location: receipt.location,
    };

    if args.json {
        crate::json_out::data(operation, &report);
    } else {
        crate::say!(
            false,
            "canon ci-runs add: recorded {}/{}/{} ({} cases: {} passed, {} failed, {} skipped; {} archived) at {}",
            report.provider,
            report.run,
            report.attempt,
            report.cases,
            report.passed,
            report.failed,
            report.skipped,
            report.archived,
            report.location,
        );
    }
    0
}

fn bind_refusal(error: &BindError) -> CliError {
    let code = match error {
        BindError::Contradiction(_) => "EVIDENCE_REPORT_CONFLICT",
        BindError::Usage { kind, .. } => match kind {
            BindKind::Invalid => "EVIDENCE_BINDING_INVALID",
            BindKind::NotFound => "EVIDENCE_BINDING_NOT_FOUND",
            BindKind::Denied => "EVIDENCE_BINDING_DENIED",
            BindKind::Unavailable => "EVIDENCE_BINDING_UNAVAILABLE",
        },
    };
    let mut cli = if error.exit_code() == 1 {
        crate::cli_error::failed(code, error.message())
    } else {
        crate::cli_error::refused(code, error.message())
    };
    if let Some(hint) = error.hint() {
        cli = cli.hint(atip::Hint::text(hint));
    }
    if let Some(field) = error.field() {
        cli = cli.field(field);
    }
    cli
}
