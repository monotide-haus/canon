//! `canon roadmap` — declarative roadmap and repository status snapshot verification (0.60).

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum RoadmapCommand {
    /// Validate spec/roadmap.json (v2), and the status snapshot (v3) that `roadmap.status_path` names, against local git history and the canon ledger; reads only
    Check(RoadmapCheckArgs),
}

/// The flags of `roadmap check`.
#[derive(Debug, Args)]
pub struct RoadmapCheckArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    /// Treat missing files and non-blocking drift findings as failures even when `roadmap.require_present` is false
    #[arg(long)]
    pub strict: bool,
    #[arg(from_global)]
    pub json: bool,
}
