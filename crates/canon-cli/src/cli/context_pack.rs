//! `canon context-packs` — the clap tree of the group.

use clap::{Args, Subcommand};
use std::path::PathBuf;

/// The flags of `context-packs create`.
#[derive(Debug, clap::Args)]
pub struct ContextPackAddArgs {
    /// Repository-relative input manifest
    #[arg(long, value_name = "FILE")]
    pub manifest: PathBuf,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum ContextPackCommand {
    /// Create an immutable context pack from a repository-local JSON manifest
    #[command(name = "create")]
    Add(ContextPackAddArgs),
    /// Show a context pack after verifying its manifest and content objects
    #[command(name = "get")]
    Show(ContextPackShowArgs),
    /// Verify a context pack's manifest and immutable content objects
    Verify(ContextPackVerifyArgs),
}

#[derive(Debug, Args)]
pub struct ContextPackShowArgs {
    /// Context pack id (sha256:<64 hex digits>), or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub pack: String,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ContextPackVerifyArgs {
    /// Context pack id (sha256:<64 hex digits>), or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub pack: String,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
