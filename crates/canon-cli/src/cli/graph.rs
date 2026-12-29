//! `canon graph`: plan-graph lineage audit commands.

use clap::{Args, Subcommand};

use crate::cli::RepoArgs;

#[derive(Debug, Subcommand)]
pub enum GraphCommand {
    /// Audit end-to-end lineage across directives, design items, subjects, changes, milestones, workflows, works, and releases
    Audit(GraphAuditArgs),
}

#[derive(Debug, Args)]
pub struct GraphAuditArgs {
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
