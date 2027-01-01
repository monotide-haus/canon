//! `canon docs`: design document structural and grounding lint commands.

use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum DocsCommand {
    /// Lint one or more design documents against the `design-doc/*` structural rules
    Check(DocsCheckArgs),
    /// Assign `TBR-NN` tracking IDs to untracked certainty markers and append `{#open-questions}` rows
    Number(DocsNumberArgs),
}

#[derive(Debug, Args)]
pub struct DocsNumberArgs {
    /// Markdown design document path(s) to number
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,
    /// Owner recorded in newly added `{#open-questions}` rows (defaults to YAML frontmatter `owner:`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub owner: Option<String>,
    /// Resolution due date or condition recorded in newly added `{#open-questions}` rows
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub due: Option<String>,
    /// JSON file supplying explicit question text (or `legend`/`answered` classification) for `[미결]` markers
    #[arg(long, value_name = "FILE")]
    pub questions: Option<PathBuf>,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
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
