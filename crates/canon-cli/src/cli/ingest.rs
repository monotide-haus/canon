//! `canon ingest-plans` and `canon ingest-records` — the clap tree of the two operations.

use canon_model::RunId;
use clap::{Args, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub enum IngestCommand {
    /// Import review/divergence/task/handoff records and derive verdicts
    Records(IngestRecordsArgs),
    /// Import plans as Change/Task records: canon's own .canon/changes, then the configured external sources (superpowers)
    Plans(IngestPlansArgs),
}

#[derive(Debug, Args)]
pub struct IngestRecordsArgs {
    /// Keep polling instead of exiting after one pass
    #[arg(long)]
    pub watch: bool,
    /// Seconds between polls
    #[arg(long, default_value_t = 30, value_name = "N", value_parser = crate::cli::safe_min0)]
    pub interval_secs: u64,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
    /// Attribute this pass's trajectories to a dispatched run (a RunId minted by `canon runs create`), or 8 or more digits of its short number
    #[arg(long = "run", value_name = "RUN_ID", value_parser = crate::dispatch::parse_run_id)]
    pub run_id: Option<RunId>,
}

#[derive(Debug, Args)]
pub struct IngestPlansArgs {
    /// One-shot override: import this dialect's --plan-source root (requires --plan-source)
    #[arg(long, value_name = "NAME")]
    pub dialect: Option<String>,
    /// One-shot override's source root (paired with --dialect)
    #[arg(long, value_name = "DIR")]
    pub plan_source: Option<PathBuf>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}
