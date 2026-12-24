//! `canon records` — the clap tree of the group.

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum RecordsCommand {
    /// List the records a canon server answered as done that are missing since its git host was put back, and mark those that could have stopped a change; reads only
    Missing(RecordsMissingArgs),
}

/// The flags of `records missing`.
#[derive(Debug, Args)]
pub struct RecordsMissingArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
