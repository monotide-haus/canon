//! `canon items`: the clap tree of the group.

use clap::{Args, Subcommand};

use crate::paging::PageFlags;

#[derive(Debug, Subcommand)]
pub enum ItemCommand {
    /// List what a work can be about: headings with an id, entries of JSON lists, scenarios and the standing subjects
    #[command(
        after_help = "Examples:\n  canon items list\n  canon items list --source design\n  canon items list --below design#login --json\n\n`items.sources` in canon.yaml names the files. A `#` heading is an item when it ends in one `{#name}`; the others are counted. A heading underlined with `===` or `---` is none."
    )]
    List(ItemListArgs),
}

#[derive(Debug, Args)]
pub struct ItemListArgs {
    /// Only the items of this source: an `id` of `items.sources`, `scenario` or `standing`
    #[arg(long, value_name = "SOURCE_ID")]
    pub source: Option<String>,
    /// Only the items below this one, at any depth, as `<source>#<item>`
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub below: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub page: PageFlags,
    #[arg(from_global)]
    pub json: bool,
}
