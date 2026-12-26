//! `canon directives`: the clap tree of the group.

use clap::{Args, Subcommand};

use crate::cli::works::KeyArgs;
use crate::cli::{AuthorArgs, RepoArgs};
use crate::directives::DirectiveState;
use crate::paging::PageFlags;

#[derive(Debug, Subcommand)]
pub enum DirectiveCommand {
    /// Say of each directive you name what became of it: its state, the works and the line it stands on, and when it last moved
    #[command(
        after_help = "Examples:\n  canon directives list 41 42/1 42/2\n  canon directives list 41 42/1 42/2 --left\n  canon directives list --input numbers.json --all --json\n\ncanon keeps no list of directives, so you give the numbers: one nobody works on is in no record. A long list goes into a\nrequest document, `{\"directives\": [\"41/1\", \"42\"]}`. A number that ends in `/<n>` is the nth thing a directive asks for.\n`in_work`, `done` and `open` are computed from the works that name the number; `settled`, `answered` and `nothing` come\nfrom `canon directives mark`. `unknown` says that something could not be read."
    )]
    List(DirectiveListArgs),
    /// Show one directive with everything its state stands on: works, line, items, and the things it asks for
    #[command(
        after_help = "Examples:\n  canon directives get 41\n  canon directives get 41~2 --json\n\nAn id holds no `/`: the second thing directive 41 asks for, `41/2`, is `41~2` here, as `directives list` prints it under `id`."
    )]
    Get(DirectiveGetArgs),
    /// Say of a directive what no work can say: which items are what it asks for, that an answer ended it, that there is nothing to do, or that it is open again
    #[command(
        after_help = "Examples:\n  canon directives mark 41/1 settled --into design#login --into design#lockout\n  canon directives mark 41/2 answered --decision '#412'\n  canon directives mark 41/3 nothing --reason 'the page has had it since May'\n  canon directives mark 41/2 open --reason 'the answer leaves out the second screen'\n\n`settled` turns into `done` by itself once each item was built after this line. The items are of the repository you call it in.\nA line is only ever added: the last one counts."
    )]
    Mark(DirectiveMarkArgs),
}

#[derive(Debug, Args)]
pub struct DirectiveListArgs {
    /// The numbers of the directives as their ledger has them, `<number>/<n>` for the nth thing one asks for
    #[arg(id = "directives", value_name = "N")]
    pub directives: Vec<String>,
    /// Only those in this state: `in_work` when an open work names it, `done` when the work ended with a result or everything it is settled into was built, `settled` while that is not so, `answered` and `nothing` as a line says, `unknown` when something could not be read, `open` for all others
    #[arg(long, value_enum, value_name = "STATE")]
    pub directive_state: Option<DirectiveState>,
    /// Only what is left: those that are `open`, `settled` or `unknown`
    #[arg(long)]
    pub left: bool,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[command(flatten)]
    pub page: PageFlags,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct DirectiveGetArgs {
    /// The number of the directive with `/` written `~`, as `directives list` prints it under `id`: `41~2` for `41/2`
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// What `canon directives mark` says of a directive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum DirectiveMarkArg {
    Settled,
    Answered,
    Nothing,
    Open,
}

#[derive(Debug, Args)]
pub struct DirectiveMarkArgs {
    /// The number of the directive as its ledger has it, `<number>/<n>` for the nth thing it asks for
    #[arg(id = "directive", value_name = "N")]
    pub directive: String,
    /// `settled`: items of this repository are what it asks for, with --into; `answered`: an answer ended it, or what there is will do, with --decision; `nothing`: there is nothing to do, with --reason; `open`: it is open again, with --reason, and no earlier line and no finished work counts any more
    #[arg(value_enum, value_name = "MARK")]
    pub mark: DirectiveMarkArg,
    /// An item of this repository it is settled into, as `<source>#<item>`; once for each
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub into: Vec<String>,
    /// The decision, as something that can be opened: `decision:<reference>`, an address, `#<number>`, `<owner/name>#<number>`, a commit or `evidence:<id>`
    #[arg(long, value_name = "REF", value_parser = crate::cli::trimmed)]
    pub decision: Option<String>,
    /// Why, in one line and your own words. It stays in the records for good, so it is no place for what somebody said
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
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
