//! `canon ci-runs` — the clap tree of the group.

use clap::{Args, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub enum CiRunsCommand {
    /// Record one complete CI test run (all test reports combined) as a single `ci_run` record
    #[command(
        after_help = "Examples:\n  canon ci-runs add --report junit:shard1.xml --report junit:shard2.xml --from-ci\n  canon ci-runs add --report junit:target/junit.xml\n\nRecords one complete test suite run (`ci_run`) without writing per-scenario evidence or\nmodifying reviews. Keeping the newest `--keep` (default 5) records in `.canon/ledger/kind=ci_run/`,\nolder records move to `.canon/archive/kind=ci_run/`.\n\nRefused before writing when:\n  - no `--report` is given, or any report is unreadable/malformed\n  - `--from-ci` is run outside GitHub Actions (`CI_ENV_REQUIRED`), on a pull-request event\n    (`CI_RUN_PR_CONFLICT`), or on a work tree whose code differs from HEAD (`CI_WORKTREE_CONFLICT`)\n  - `--rev` names a commit that does not exist in git (`COMMIT_REQUIRED`)"
    )]
    Add(CiRunsAddArgs),
}

#[derive(Debug, Args)]
pub struct CiRunsAddArgs {
    /// Test report to include in this CI run, `junit:<path>`, `cucumber:<path>` or `swift-testing:<path>`; repeatable
    #[arg(long = "report", required = true, value_name = "FORMAT:PATH", value_parser = crate::evidence_attach::parse_report_spec)]
    pub reports: Vec<(canon_model::ReportFormat, PathBuf)>,
    /// Read CI run identity from the GitHub Actions environment (`GITHUB_ACTIONS`, `GITHUB_RUN_ID`, `GITHUB_RUN_ATTEMPT`, `GITHUB_SERVER_URL`, `GITHUB_REPOSITORY`, `GITHUB_SHA`); refuses pull-request events and dirty work trees
    #[arg(long)]
    pub from_ci: bool,
    /// Mark this run as coming from a non-default branch (ignored by `ci-run-stale` judgment)
    #[arg(long)]
    pub non_default_branch: bool,
    /// Maximum number of active `ci_run` records to keep in the ledger; older records move to `.canon/archive/kind=ci_run/`
    #[arg(long, value_name = "N", default_value_t = 5, value_parser = crate::cli::safe_min1)]
    pub keep: u64,
    /// Per-file size limit for parsed reports, in MiB
    #[arg(long, value_name = "N", default_value_t = canon_gate::DEFAULT_MAX_ARTIFACT_MIB, value_parser = crate::cli::safe_min1)]
    pub max_artifact_mib: u64,
    /// The actor id recorded on the envelope
    #[arg(long = "actor", default_value = "ci", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
