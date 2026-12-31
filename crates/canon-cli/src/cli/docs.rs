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
    /// Grandfather unchanged-section errors already present at this git revision (requires `--until` and `--approval-ref`)
    #[arg(long, value_name = "REV", value_parser = crate::cli::trimmed)]
    pub changed_since: Option<String>,
    /// RFC 3339 deadline after which `--changed-since` expires and all sections must pass with zero errors
    #[arg(long, value_name = "TIMESTAMP")]
    pub until: Option<String>,
    /// Approval reference authorizing the temporary `--changed-since` migration window
    #[arg(long = "approval-ref", value_name = "REF", value_parser = crate::cli::trimmed)]
    pub approval_ref: Option<String>,
    #[arg(from_global)]
    pub json: bool,
}
