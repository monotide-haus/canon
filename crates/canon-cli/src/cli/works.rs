//! `canon works`: the clap tree of the group.

use std::path::PathBuf;

use clap::{Args, Subcommand};

use crate::cli::{AuthorArgs, RepoArgs};
use crate::paging::PageFlags;

#[derive(Debug, Subcommand)]
pub enum WorkCommand {
    /// Look for what exists: for each word one line per repository, then the works and results that have it
    #[command(
        after_help = "Examples:\n  canon works search login lockout\n  canon works search --item design#login\n\nThe answer says where to look, not whether it is the same thing: open the places it names."
    )]
    Search(WorkSearchArgs),
    /// Open a work on one or more items; whoever opens it holds it
    #[command(
        after_help = "Examples:\n  canon works open design#login\n  canon works open design#login --because wrong:3f2a91bc\n  canon works open design#login --work-kind build --title 'Sign in' \\\n      --deliver text=ada --deliver code=ada --deliver tests=bo --deliver measurement=none --deliver review=cy --deliver release=none \\\n      --closest code=src/session.rs --looked tests=tests --words tests=lockout --looked text=docs --words text='sign in' --looked review=works --words review=login\n\nA small fix gives the item alone. Another kind says who delivers each row it needs (`none` for a row it does not need) and\nwhat exists already: --closest, or --looked and --words for nothing found. Rows by kind: build: text, code, tests,\nmeasurement, review, release; documentation: text, review; research: table, decision; survey: rows, table; fix: code.\nA work about the same is answered with --answer, a finished result with --because."
    )]
    Open(Box<WorkOpenArgs>),
    /// Show one work: its state, who holds it, its draft and brief, what it waits for, its results
    Get(WorkGetArgs),
    /// List the works of the repository, the last opened first
    List(WorkListArgs),
    /// Hold a work nobody holds; the answer has its brief, its draft and the rows left
    Claim(WorkClaimArgs),
    /// Hold a work somebody else holds, with a reason that is recorded
    TakeOver(WorkTakeOverArgs),
    /// Save the draft of the next brief of a work you hold
    Save(WorkSaveArgs),
    /// Let go of a work, or of every work this session holds when none is named
    #[command(
        after_help = "Examples:\n  canon works release 5ad569a6\n  canon works release --actor ada --session s-1\n\nThe second form is for the end of a session: call it from the end hook of your harness."
    )]
    Release(WorkReleaseArgs),
    /// Hand a work you hold to somebody else, with a brief
    Hand(WorkHandArgs),
    /// Record a question to a person
    Ask(WorkAskArgs),
    /// Record what a work waits for
    Wait(WorkStopArgs),
    /// Record what a work keeps from going on
    Block(WorkStopArgs),
    /// End a question, a wait or a block
    Settle(WorkSettleArgs),
    /// Say of a work done separately whether that is right; for another agent than its author
    Look(WorkLookArgs),
    /// Close a work you hold with the result of each deliverable
    #[command(
        after_help = "Examples:\n  canon works close --delivered code=3f2a91bc\n  canon works close 5ad569a6 --delivered table=docs/branches.json --delivered rows=docs/branches.json --rows rows.txt\n\nWithout an id: the one work this session holds. A result is a commit, a file of the repository, `evidence:<id>` or\n`decision:<reference>`; --passed names the work that delivers a row instead."
    )]
    Close(WorkCloseArgs),
    /// Withdraw an open work; the reason is shown to the next who opens one on the same items
    Withdraw(WorkWithdrawArgs),
}

/// The key of a repeat.
#[derive(Debug, Args)]
pub struct KeyArgs {
    /// A repeat of this call with the same key records nothing new and gives the same answer
    #[arg(long, value_name = "KEY", value_parser = crate::cli::trimmed)]
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Args)]
pub struct WorkSearchArgs {
    /// The words to look for, each on its own
    #[arg(id = "word", value_name = "WORD", value_parser = crate::cli::trimmed)]
    pub word: Vec<String>,
    /// Also the works and results of this item, the current result first
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub item: Option<String>,
    /// Show at most this many works
    #[arg(long, value_parser = crate::cli::safe_min1, value_name = "LIMIT", default_value = "10")]
    pub limit: Option<u64>,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorkOpenArgs {
    /// What the work is about: `<source>#<item>`, or `<owner/name>:<source>#<item>` in another repository
    #[arg(id = "items", value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub items: Vec<String>,
    /// What kind of work it is; a work on one item without a list is a fix when none is given
    #[arg(long, value_enum, value_name = "KIND")]
    pub work_kind: Option<KindArg>,
    /// What the work is called (default: the title of its first item)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub title: Option<String>,
    /// The list the work is about: a text file with one row a line, `<row>` or `<row><TAB><version>`
    #[arg(long, value_name = "PATH")]
    pub rows: Option<PathBuf>,
    /// Who delivers a row, `<row>=<actor>`; `<row>=none` for one the work does not need
    #[arg(long, value_name = "TEXT")]
    pub deliver: Vec<String>,
    /// The closest thing there is for a row, `<row>=<place>`
    #[arg(long, value_name = "TEXT")]
    pub closest: Vec<String>,
    /// Where nothing was found for a row, `<row>=<place>`; goes with --words
    #[arg(long, value_name = "TEXT")]
    pub looked: Vec<String>,
    /// The words used where nothing was found for a row, `<row>=<words>`
    #[arg(long = "words", value_name = "TEXT")]
    pub searched: Vec<String>,
    /// What may already do a row, `<row>=<place>`; goes with --tried and --gave
    #[arg(long, value_name = "TEXT")]
    pub able: Vec<String>,
    /// The input it was tried with, `<row>=<input>`
    #[arg(long, value_name = "TEXT")]
    pub tried: Vec<String>,
    /// What it gave for that input, `<row>=<outcome>`
    #[arg(long, value_name = "TEXT")]
    pub gave: Vec<String>,
    /// How this work stands to an open or a withdrawn one: `join`, `use`, `rest`, `split` or `separately`, as `<answer>:<work>`
    #[arg(long, value_name = "TEXT")]
    pub answer: Vec<String>,
    /// Why the work is done separately
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
    /// Why a finished result is opened again: `after`, `omitted`, `wrong`, `changed` or `conflicts`, as `<reason>:<work>`
    #[arg(long, value_name = "TEXT")]
    pub because: Option<String>,
    /// The number of a directive the work answers, never its text
    #[arg(long, value_name = "N")]
    pub directive: Vec<String>,
    /// A branch the work is done on
    #[arg(long, value_name = "REF")]
    pub branch: Vec<String>,
    /// Keep in the records only the id, the state and the times; on a canon server alone
    #[arg(long)]
    pub private: bool,
    /// Open it for somebody else to claim
    #[arg(long)]
    pub no_claim: bool,
    /// The id of the new work (default: canon makes one)
    #[arg(long, value_name = "WORK_ID")]
    pub work: Option<String>,
    #[command(flatten)]
    pub key: KeyArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum KindArg {
    Build,
    Documentation,
    Research,
    Survey,
    Fix,
}

#[derive(Debug, Args)]
pub struct WorkGetArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Show every event whole
    #[arg(long)]
    pub events: bool,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorkListArgs {
    /// Only what this actor and session hold; on a canon server also what this machine keeps to send later
    #[arg(long)]
    pub mine: bool,
    /// Only the works on this item
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub item: Option<String>,
    /// Only the works in this state
    #[arg(long, value_enum, value_name = "STATE")]
    pub work_state: Option<StateArg>,
    /// Only the works that answer one of these directives
    #[arg(long, value_name = "N")]
    pub directive: Vec<String>,
    /// Only the works done separately that no other agent has looked at
    #[arg(long)]
    pub unread_separate: bool,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[command(flatten)]
    pub page: PageFlags,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum StateArg {
    Open,
    Closed,
    Withdrawn,
}

#[derive(Debug, Args)]
pub struct WorkClaimArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorkTakeOverArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Why it is taken from its holder, who is told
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

#[derive(Debug, Args)]
pub struct WorkSaveArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// The draft: a text file
    #[arg(long, value_name = "PATH")]
    pub file: PathBuf,
    /// Where the rows of the list stand: a text file with one row a line, `<row><TAB><state><TAB><proof>`
    #[arg(long, value_name = "PATH")]
    pub rows: Option<PathBuf>,
    /// The number of your hold (default: the hold this actor and session have)
    #[arg(long, value_name = "N")]
    pub number: Option<u32>,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorkReleaseArgs {
    /// The work to let go of (default: every work this actor and session hold)
    #[arg(id = "work", value_name = "WORK_ID")]
    pub work: Option<String>,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorkHandArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Who goes on with it
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub receiver: String,
    /// The brief for them: a text file
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Where the rows of the list stand (default: as last saved), as `works save` takes them
    #[arg(long, value_name = "PATH")]
    pub rows: Option<PathBuf>,
    /// The number of your hold (default: the hold this actor and session have)
    #[arg(long, value_name = "N")]
    pub number: Option<u32>,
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
pub struct WorkAskArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// The person who is asked
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub whom: String,
    /// Where the question stands: a link, an issue, a ticket
    #[arg(long = "ref", value_name = "TEXT")]
    pub reference: Option<String>,
    /// The question in one line
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    #[command(flatten)]
    pub key: KeyArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// `works wait` and `works block`.
#[derive(Debug, Args)]
pub struct WorkStopArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// What it waits for, or the work it keeps from going on
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub on: String,
    /// Where that stands: a link, an issue, a ticket
    #[arg(long = "ref", value_name = "TEXT")]
    pub reference: Option<String>,
    /// More about it in one line
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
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
pub struct WorkSettleArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// The question, wait or block that ends (default: the only one that stands)
    #[arg(long, value_name = "NAME")]
    pub event: Option<String>,
    /// Where the answer stands: a link, an issue, a ticket
    #[arg(long = "ref", value_name = "TEXT")]
    pub reference: Option<String>,
    /// The answer in one line
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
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
pub struct WorkLookArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// `separate`: the works are rightly separate; `same`: they are one work
    #[arg(long, value_enum)]
    pub verdict: VerdictArg,
    /// Why, in one line
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    #[command(flatten)]
    pub key: KeyArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum VerdictArg {
    Separate,
    Same,
}

#[derive(Debug, Args)]
pub struct WorkCloseArgs {
    /// The work to close (default: the one work this actor and session hold)
    #[arg(id = "work", value_name = "WORK_ID")]
    pub work: Option<String>,
    /// The result of a deliverable, `<row>=<commit>`, `<row>=<file>`, `<row>=evidence:<id>` or `<row>=decision:<reference>`
    #[arg(long, value_name = "TEXT")]
    pub delivered: Vec<String>,
    /// The work that delivers a row instead, `<row>=<work>`
    #[arg(long, value_name = "TEXT")]
    pub passed: Vec<String>,
    /// Where each row of the list stands (default: as last saved), as `works save` takes them; the states are `done`, `open` and `not_applicable`
    #[arg(long, value_name = "PATH")]
    pub rows: Option<PathBuf>,
    /// The commit the list was true for
    #[arg(long, value_name = "REV", default_value = crate::git_rev::DEFAULT_REV)]
    pub rev: String,
    /// Show this result first to whoever looks for its items
    #[arg(long)]
    pub current: bool,
    /// The number of your hold (default: the hold this actor and session have)
    #[arg(long, value_name = "N")]
    pub number: Option<u32>,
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
pub struct WorkWithdrawArgs {
    /// The work: its id, or 8 or more digits of its short number; or what this machine keeps, by the id `works list --mine` shows
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Why it is given up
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

#[derive(Debug, Args)]
pub struct WorksIndexArgs {
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorksBackupArgs {
    /// The file the copy is written to; one that is there is replaced
    #[arg(long, value_name = "FILE")]
    pub output: PathBuf,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
