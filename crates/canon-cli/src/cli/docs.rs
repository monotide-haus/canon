//! `canon docs`: design document structural and grounding lint commands.

use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum DocsCommand {
    /// Lint one or more design documents against the `design-doc/*` structural rules
    Check(DocsCheckArgs),
}

#[derive(Debug, Args)]
pub struct DocsCheckArgs {
    /// Markdown design document path(s) to check
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,
    /// Skip chapter-level checks (`frontmatter-required`, `chapter-structure`) for a feature-section excerpt
    #[arg(long)]
    pub section_only: bool,
    /// JSON file mapping superseded ground IDs (`{"old_id": "new_id"}`) for `design-doc/superseded-ground`
    #[arg(long, value_name = "FILE")]
    pub supersedes: Option<PathBuf>,
    #[arg(from_global)]
    pub json: bool,
}
