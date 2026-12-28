//! `canon milestones`: the clap tree of the group.

use clap::{Args, Subcommand};

use crate::cli::RepoArgs;
use crate::paging::PageFlags;

#[derive(Debug, Subcommand)]
pub enum MilestoneCommand {
    /// List the milestones of the roadmap with the state of each, computed from what it names
    #[command(
        after_help = "Examples:\n  canon milestones list\n  canon milestones list --limit 20 --json\n\nA state is `planned`, `in_progress`, `done` or `unknown`, and is computed on every call: from `links.items`, else from\n`links.works` and `links.chains`, else from `links.canon` and `links.changes`, else from `links.release`. A milestone that\nnames none of these is never done. `unknown` says that something it names could not be read."
    )]
    List(MilestoneListArgs),
    /// Show one milestone: its state, what it was counted from, and what is left, each with what its state stands on
    #[command(
        after_help = "Examples:\n  canon milestones get first-release\n  canon milestones get first-release --json"
    )]
    Get(MilestoneGetArgs),
}

#[derive(Debug, Args)]
pub struct MilestoneListArgs {
    #[command(flatten)]
    pub repo: RepoArgs,
    #[command(flatten)]
    pub page: PageFlags,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct MilestoneGetArgs {
    /// The `id` of the milestone in the roadmap
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
