//! `canon items`: the clap tree of the group.

use clap::{Args, Subcommand};

use crate::cli::works::KeyArgs;
use crate::cli::{AuthorArgs, RepoArgs};
use crate::paging::PageFlags;

#[derive(Debug, Subcommand)]
pub enum ItemCommand {
    /// List what a work can be about: headings with an id, entries of JSON lists, scenarios and the standing subjects
    #[command(
        after_help = "Examples:\n  canon items list\n  canon items list --source design\n  canon items list --below design#login --json\n  canon items list --item-state open\n\n`items.sources` in canon.yaml names the files. A `#` heading is an item when it ends in one `{#name}`; the others are counted. A heading underlined with `===` or `---` is none. A state is computed from the works, the evidence and the lines about an item: one built before canon knew works reads as open."
    )]
    List(ItemListArgs),
    /// Say where an item of a design went: only its name changed, it became another one, several, or is not built
    #[command(
        after_help = "Examples:\n  canon items replace design#login --same design#sign-in\n  canon items replace design#login --changed design#sign-in\n  canon items replace design#login --split design#code --split design#link\n  canon items replace design#login --dropped --decision '#412' --instead design#sign-in\n  canon items replace --source screens --dropped --decision decision:77\n  canon items replace design#login --same design#sign-in --diff 3f2a91bc..HEAD\n  canon items replace --moved --diff origin/main..HEAD --dry-run\n  canon items replace --source screens --back\n\nThe old id may be gone from the files: it is known when it stood where this branch left the default one, or at the\nbase of --diff, or when a line speaks of it. A new one is there. `--same` with the old id itself says that the item came back. A later line wins over an earlier one.\n\n`--moved` writes the `same` line of every section the range takes away that stands at exactly one place at its end,\nunder a new id with the same name and title, the same file before any other. The others are named and left to say.\n\n`--back` says of a dropped source that is in the settings again that its items are the same ones come back: one `same`\nline for each, to itself."
    )]
    Replace(ItemReplaceArgs),
    /// Put an item off until a day is over; then it is open again
    Defer(ItemDeferArgs),
    /// Say of an item that there is nothing to build, that it means something else now, or that somebody looked at it since
    #[command(
        after_help = "Examples:\n  canon items mark design#principles note --reason 'it only explains'\n  canon items mark design#login changed --decision '#412'\n  canon items mark design#login looked --for 5ad569a6\n\n`changed` lists the works, the scenarios and the milestones that name the item. `canon items list` shows each of these works\nand scenarios until whoever works on it looked, or the scenario was reviewed again. A changed wording asks for nothing."
    )]
    Mark(ItemMarkArgs),
}

#[derive(Debug, Args)]
pub struct ItemListArgs {
    /// Only the items of this source: an `id` of `items.sources`, `scenario` or `standing`
    #[arg(long, value_name = "SOURCE_ID")]
    pub source: Option<String>,
    /// Only the items below this one, at any depth, as `<source>#<item>`
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub below: Option<String>,
    /// Only the items in this state; the first that fits an item: `dropped` and `note` (nothing to build) as a line says, `in_work` when an open work is about it, `built` when a finished work, all scenarios right below it or the last survey show it, `deferred` until its day has passed, `open` for all others
    #[arg(long, value_enum, value_name = "STATE")]
    pub item_state: Option<crate::works::items::ItemState>,
    /// Only the sections of the design that do not go together with what is built: written and not built yet, built in part, or built and since then changed in the text or in the code alone
    #[arg(long)]
    pub out_of_step: bool,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[command(flatten)]
    pub page: PageFlags,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ItemReplaceArgs {
    /// The item that went, as `<source>#<item>`
    #[arg(id = "item", value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub item: Option<String>,
    /// Every item of this source instead of one; goes with --dropped or --back
    #[arg(long, value_name = "SOURCE_ID")]
    pub source: Option<String>,
    /// Only the name or the place changed: the item it is now, which keeps its results
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub same: Option<String>,
    /// Its meaning changed: the item it became
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub changed: Option<String>,
    /// It is several items now: one of them, once for each
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub split: Vec<String>,
    /// It is not built; goes with --decision
    #[arg(long)]
    pub dropped: bool,
    /// The decision, as something that can be opened: `decision:<reference>`, an address, `#<number>`, `<owner/name>#<number>`, a commit or `evidence:<id>`
    #[arg(long, value_name = "REF", value_parser = crate::cli::trimmed)]
    pub decision: Option<String>,
    /// An item that takes the place of a dropped one; several times for several
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub instead: Vec<String>,
    /// Git revision range (`<base>..<head>`) the item left in: the old id is read at its base, not where this branch left the default one; with --moved, the range whose items are compared
    #[arg(long, value_name = "REF")]
    pub diff: Option<String>,
    /// Instead of one item: write the `same` line of every section of the range of --diff that has exactly one place at its end
    #[arg(long)]
    pub moved: bool,
    /// With --source: the source that was dropped is there again; write the `same` line of each of its items that says so
    #[arg(long)]
    pub back: bool,
    #[command(flatten)]
    pub dry: crate::cli::DryRunArgs,
    #[command(flatten)]
    pub key: KeyArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ItemDeferArgs {
    /// The item, as `<source>#<item>`
    #[arg(id = "item", value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub item: String,
    /// The last day it is put off; of a time, its day (UTC)
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub until: chrono::DateTime<chrono::Utc>,
    /// Why, in one line
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    #[command(flatten)]
    pub key: KeyArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// What `canon items mark` says of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum MarkArg {
    Note,
    Changed,
    Looked,
}

#[derive(Debug, Args)]
pub struct ItemMarkArgs {
    /// The item, as `<source>#<item>`
    #[arg(id = "item", value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub item: String,
    /// `note`: there is nothing to build, with --reason; `changed`: it kept its id and means something else now, with --decision; `looked`: whoever works on it looked at the changed item, with --for
    #[arg(value_enum, value_name = "MARK")]
    pub mark: MarkArg,
    /// Why there is nothing to build, in one line
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
    /// The decision, as something that can be opened: `decision:<reference>`, an address, `#<number>`, `<owner/name>#<number>`, a commit or `evidence:<id>`
    #[arg(long, value_name = "REF", value_parser = crate::cli::trimmed)]
    pub decision: Option<String>,
    /// The work it was looked at for; its holder says so, or anybody when nobody holds it
    #[arg(long = "for", value_name = "WORK_ID")]
    pub for_work: Option<String>,
    #[command(flatten)]
    pub key: KeyArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
