//! `canon milestones`: the clap tree of the group.

use clap::{Args, Subcommand};

use crate::cli::{AuthorArgs, RepoArgs};
use crate::paging::PageFlags;

#[derive(Debug, Subcommand)]
pub enum MilestoneCommand {
    /// List the milestones of the roadmap with the state of each, computed from what it names
    #[command(
        after_help = "Examples:\n  canon milestones list\n  canon milestones list --limit 20 --json\n\nA state is `planned`, `in_progress`, `done` or `unknown`, and is computed on every call: from `links.items`, else from\n`links.canon` and `links.changes`, else from `links.works` and `links.chains`, else from `links.release`. A milestone that\nnames none of these is never done. `unknown` says that something it names could not be read."
    )]
    List(MilestoneListArgs),
    /// Show one milestone: its state, what it was counted from, and what is left, each with what its state stands on
    #[command(
        after_help = "Examples:\n  canon milestones get first-release\n  canon milestones get first-release --json"
    )]
    Get(MilestoneGetArgs),
    /// Set or reschedule a milestone's target date and record a `milestone_event` in the ledger
    #[command(
        after_help = "Examples:\n  canon milestones reschedule first-release --target 2027-02-15 --reason 'upstream API delayed'\n  canon milestones reschedule first-release --target 2027-03-01 --reason 'scope expanded' --decision '#42'"
    )]
    Reschedule(MilestoneRescheduleArgs),
    /// Declare the current health of a milestone and record a `milestone_event` in the ledger
    #[command(
        after_help = "Examples:\n  canon milestones health first-release --health at-risk --note 'review queue growing'"
    )]
    Health(MilestoneHealthArgs),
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

#[derive(Debug, Args)]
pub struct MilestoneRescheduleArgs {
    /// The `id` of the milestone in the roadmap
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Target date (`YYYY-MM-DD`) to set or move the milestone to
    #[arg(long, value_name = "TIMESTAMP", value_parser = crate::cli::trimmed)]
    pub target: String,
    /// Why the target date was set or moved
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    /// Decision reference authorizing the reschedule
    #[arg(long, value_name = "REF", value_parser = crate::cli::trimmed)]
    pub decision: Option<String>,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum MilestoneHealthArg {
    #[value(name = "on-track")]
    OnTrack,
    #[value(name = "at-risk")]
    AtRisk,
    #[value(name = "off-track")]
    OffTrack,
}

impl From<MilestoneHealthArg> for canon_model::milestone_event::MilestoneHealth {
    fn from(arg: MilestoneHealthArg) -> Self {
        match arg {
            MilestoneHealthArg::OnTrack => Self::OnTrack,
            MilestoneHealthArg::AtRisk => Self::AtRisk,
            MilestoneHealthArg::OffTrack => Self::OffTrack,
        }
    }
}

#[derive(Debug, Args)]
pub struct MilestoneHealthArgs {
    /// The `id` of the milestone in the roadmap
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Declared milestone health: `on-track`, `at-risk` or `off-track`
    #[arg(long, value_enum, value_name = "STATE")]
    pub health: MilestoneHealthArg,
    /// Short note explaining the declared health
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub note: String,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
