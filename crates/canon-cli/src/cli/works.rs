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
    /// Say what a work that came from another tool is about and delivers, and compare it with the others
    #[command(
        after_help = "Examples:\n  canon works describe 5ad569a6 design#login\n  canon works describe 5ad569a6 design#login design#account --work-kind documentation --deliver text=ada --deliver review=bo\n\nSuch a work can be claimed and saved without it, and is handed over or closed only after it. The kind, the deliverables, the\nanswers and the reason are those of `canon works open`; what exists already is not asked for, since the work is under way."
    )]
    Describe(Box<WorkDescribeArgs>),
    /// Add what was looked for to the search record of an open work
    #[command(
        after_help = "Examples:\n  canon works searched 5ad569a6 --closest code=src/session.rs\n  canon works searched 5ad569a6 --looked tests=tests --words tests=lockout\n\nAnybody who may write in the repository can, also while another holds the work. The options are those of `canon works open`."
    )]
    Searched(Box<WorkSearchedArgs>),
    /// Bind an open work directly to milestones or record why it is off-roadmap
    #[command(
        after_help = "Examples:\n  canon works align 5ad569a6 --milestone first-release\n  canon works align 5ad569a6 --off-roadmap \"urgent security hotfix\"\n\nAnybody who may write in the repository can, also while another holds the work or before it is described. A later call replaces the previous direct alignment."
    )]
    Align(Box<WorkAlignArgs>),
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
    Wait(WorkWaitArgs),
    /// Record what a work keeps from going on
    Block(WorkStopArgs),
    /// End a question, a wait or a block
    Settle(WorkSettleArgs),
    /// Settle standing release waits whose target `<owner/repo>@<semver>` is satisfied by a released version
    SettleReleased(WorkSettleReleasedArgs),
    /// Say of a work done separately whether that is right; for another agent than its author
    Look(WorkLookArgs),
    /// Close a work you hold with the result of each deliverable and a structured closing report
    #[command(
        after_help = "Examples:\n  canon works close --delivered code=3f2a91bc --what-changed 'Added retry backoff to sync client' --verified-at 3f2a91bc --observation-surface repo-test\n  canon works close 5ad569a6 --delivered table=docs/branches.json --delivered rows=docs/branches.json --rows rows.txt --what-changed 'Updated branch inventory table'\n\nWithout an id: the one work this session holds. A result is a commit, a file of the repository, `evidence:<id>` or\n`decision:<reference>`; --passed names the work that delivers a row instead. Every close requires narrative `--what-changed` entries (or `--no-change-reason`)."
    )]
    Close(Box<WorkCloseArgs>),
    /// Record an independent or self-check revalidation of a closed work
    Verify(WorkVerifyArgs),
    /// Extract closing reports of closed works by time window or directive, hoisting unverified and flagged items first
    Report(WorkReportArgs),
    /// Withdraw an open work; the reason is shown to the next who opens one on the same items
    Withdraw(WorkWithdrawArgs),
    /// Check whether an actor is allowed to hold or receive the active (or named) stage of a work
    CheckDispatch(WorkCheckDispatchArgs),
    /// Check whether directive(s) already have conflicting open works for another owner
    CheckDirective(WorkCheckDirectiveArgs),
    /// Calibrate raw duration estimates against actuals from closed works or an external TSV file
    Calibrate(WorkCalibrateArgs),
}

/// The key of a repeat.
#[derive(Debug, Clone, Args)]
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
    /// Also the works and results of this item, directive or address, the current result first
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_target)]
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
    /// What the work is about: `<source>#<item>`, or `<owner/name>:<source>#<item>` in another repository; an issue or pull request, `issues#<number>`, also as `<owner/name>#<number>` or its address on github.com; for a work of no repository `directive:<number>` or an address
    #[arg(id = "items", value_name = "ITEM_ID", value_parser = crate::works::items::parse_target)]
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
    /// The repository a work is for, `<owner/name>`, or `none`; needed where a repository has records and no code. Several times for several
    #[arg(long, value_name = "NAME")]
    pub for_repository: Vec<String>,
    /// Why the work is opened although no milestone applies, where a repository asks for one (`roadmap.works: require`); kept and shown by `works get`
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub off_roadmap: Option<String>,
    /// Direct milestone binding (`<id>` in this repository's roadmap, or `<owner/name>:<id>` in another). Several times for several
    #[arg(long, value_name = "MILESTONE_ID", value_parser = crate::cli::trimmed)]
    pub milestone: Vec<String>,
    /// Raw duration estimate in minutes; immutable once recorded
    #[arg(long, value_name = "N")]
    pub estimate_raw_min: Option<u32>,
    /// Declared work surface/profile (`none`, or a key configured under `workflows.work_stages`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub surface: Option<String>,
    /// Stage owner assignment `<stage>=<actor>`; required for each stage of a matched `workflows.work_stages` profile
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub stage_owner: Vec<String>,
    /// Structured intake field `<key>=<value>` required by a matched `workflows.work_stages` profile
    #[arg(long, value_name = "TEXT")]
    pub intake: Vec<String>,
    /// Path to a non-empty JSON prior-art receipt verified (including against any configured `require_prior_art_receipt_schema`) and sealed with SHA-256 when required by a matched `workflows.work_stages` profile
    #[arg(long, value_name = "PATH")]
    pub prior_art_receipt: Option<PathBuf>,
    /// Actor who commissioned this work; required when a matched `workflows.work_stages` profile sets `require_work_order`
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub commissioned_by: Option<String>,
    /// Commissioning work-order reference (ticket, message id, URL, or JSON document path when `require_work_order.require_schema` is set)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub order_ref: Option<String>,
    /// Optional initial brief text file saved as the opening draft (works with or without `--no-claim`)
    #[arg(long, value_name = "PATH")]
    pub brief: Option<PathBuf>,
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

/// `works describe`: the part of [`WorkOpenArgs`] that a work under way still lacks.
#[derive(Debug, Args)]
pub struct WorkDescribeArgs {
    /// The work: its id, one it had in the other tool, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// What the work is about, as `works open` takes it
    #[arg(id = "items", value_name = "ITEM_ID", value_parser = crate::works::items::parse_target)]
    pub items: Vec<String>,
    /// What kind of work it is; a work on one item without a list is a fix when none is given
    #[arg(long, value_enum, value_name = "KIND")]
    pub work_kind: Option<KindArg>,
    /// What the work is called (default: the title it came with)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub title: Option<String>,
    /// The list the work is about: a text file with one row a line, `<row>` or `<row><TAB><version>`
    #[arg(long, value_name = "PATH")]
    pub rows: Option<PathBuf>,
    /// Who delivers a row, `<row>=<actor>`; `<row>=none` for one the work does not need
    #[arg(long, value_name = "TEXT")]
    pub deliver: Vec<String>,
    /// How this work stands to an open or a withdrawn one: `join`, `use`, `rest`, `split` or `separately`, as `<answer>:<work>`
    #[arg(long, value_name = "TEXT")]
    pub answer: Vec<String>,
    /// Why the work is done separately
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
    /// Why a finished result is opened again: `after`, `omitted`, `wrong`, `changed` or `conflicts`, as `<reason>:<work>`
    #[arg(long, value_name = "TEXT")]
    pub because: Option<String>,
    /// The number of a directive the work answers, beside those it came with
    #[arg(long, value_name = "N")]
    pub directive: Vec<String>,
    /// A branch the work is done on, beside those it came with
    #[arg(long, value_name = "REF")]
    pub branch: Vec<String>,
    /// The repository a work is for, `<owner/name>`, or `none` (default: as it came). Several times for several
    #[arg(long, value_name = "NAME")]
    pub for_repository: Vec<String>,
    /// Why the work is opened although no milestone applies, where a repository asks for one (`roadmap.works: require`); kept and shown by `works get`
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub off_roadmap: Option<String>,
    /// Direct milestone binding (`<id>` in this repository's roadmap, or `<owner/name>:<id>` in another). Several times for several
    #[arg(long, value_name = "MILESTONE_ID", value_parser = crate::cli::trimmed)]
    pub milestone: Vec<String>,
    /// Raw duration estimate in minutes; immutable once recorded
    #[arg(long, value_name = "N")]
    pub estimate_raw_min: Option<u32>,
    /// Declared work surface/profile (`none`, or a key configured under `workflows.work_stages`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub surface: Option<String>,
    /// Stage owner assignment `<stage>=<actor>`; required for each stage of a matched `workflows.work_stages` profile
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub stage_owner: Vec<String>,
    /// Structured intake field `<key>=<value>` required by a matched `workflows.work_stages` profile
    #[arg(long, value_name = "TEXT")]
    pub intake: Vec<String>,
    /// Path to a non-empty JSON prior-art receipt verified (including against any configured `require_prior_art_receipt_schema`) and sealed with SHA-256 when required by a matched `workflows.work_stages` profile
    #[arg(long, value_name = "PATH")]
    pub prior_art_receipt: Option<PathBuf>,
    /// Actor who commissioned this work; required when a matched `workflows.work_stages` profile sets `require_work_order`
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub commissioned_by: Option<String>,
    /// Commissioning work-order reference (ticket, message id, URL, or JSON document path when `require_work_order.require_schema` is set)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub order_ref: Option<String>,
    #[command(flatten)]
    pub key: KeyArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

impl WorkDescribeArgs {
    /// The work, and what is said of it as an opening says it.
    pub fn opening(&self) -> (&str, WorkOpenArgs) {
        let opening = WorkOpenArgs {
            items: self.items.clone(),
            work_kind: self.work_kind,
            title: self.title.clone(),
            rows: self.rows.clone(),
            deliver: self.deliver.clone(),
            closest: Vec::new(),
            looked: Vec::new(),
            searched: Vec::new(),
            able: Vec::new(),
            tried: Vec::new(),
            gave: Vec::new(),
            answer: self.answer.clone(),
            reason: self.reason.clone(),
            because: self.because.clone(),
            directive: self.directive.clone(),
            branch: self.branch.clone(),
            for_repository: self.for_repository.clone(),
            off_roadmap: self.off_roadmap.clone(),
            milestone: self.milestone.clone(),
            estimate_raw_min: self.estimate_raw_min,
            surface: self.surface.clone(),
            stage_owner: self.stage_owner.clone(),
            intake: self.intake.clone(),
            prior_art_receipt: self.prior_art_receipt.clone(),
            commissioned_by: self.commissioned_by.clone(),
            order_ref: self.order_ref.clone(),
            brief: None,
            private: false,
            no_claim: false,
            work: None,
            key: self.key.clone(),
            author: self.author.clone(),
            repo: self.repo.clone(),
            json: self.json,
        };
        (&self.id, opening)
    }
}

#[derive(Debug, Args)]
pub struct WorkSearchedArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// The closest thing there is for a row, `<row>=<place>`
    #[arg(long, value_name = "TEXT")]
    pub closest: Vec<String>,
    /// Where nothing was found for a row, `<row>=<place>`; goes with --words
    #[arg(long, value_name = "TEXT")]
    pub looked: Vec<String>,
    /// The words used where nothing was found for a row, `<row>=<words>`
    #[arg(long = "words", value_name = "TEXT")]
    pub searched: Vec<String>,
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
pub struct WorkAlignArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Direct milestone binding (`<id>` in the work's repository roadmap, or `<owner/name>:<id>` in another). Several times for several
    #[arg(long, value_name = "MILESTONE_ID", value_parser = crate::cli::trimmed)]
    pub milestone: Vec<String>,
    /// Why the work stands outside any roadmap milestone; kept and shown by `works get` and `board`
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub off_roadmap: Option<String>,
    /// Directive id to detach from the work (append-only correction; permitted on closed works when not changing milestones). Several times for several
    #[arg(long = "remove-directive", value_name = "ID", value_parser = crate::cli::trimmed)]
    pub remove_directive: Vec<String>,
    /// Why the directives in `--remove-directive` are detached (required with `--remove-directive`)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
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
    Experiment,
    Proof,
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
    /// Only the works on this item, directive or address
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_target)]
    pub item: Option<String>,
    /// Only the works in this state
    #[arg(long, value_enum, value_name = "STATE")]
    pub work_state: Option<StateArg>,
    /// Only the works that answer one of these directives
    #[arg(long, value_name = "N")]
    pub directive: Vec<String>,
    /// Only the works last given to this name
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub receiver: Option<String>,
    /// Only the works for one of these repositories, `<owner/name>`, or those for `none`
    #[arg(long, value_name = "NAME")]
    pub for_repository: Vec<String>,
    /// Only the works done separately that no other agent has looked at
    #[arg(long)]
    pub unread_separate: bool,
    /// Only the works that say nothing of what there is already for a row somebody delivers
    #[arg(long)]
    pub search_not_given: bool,
    /// Only the open works nobody holds that are done already: what they owe was built or delivered since they were opened
    #[arg(long)]
    pub already_done: bool,
    /// Only the works of one of these milestones: its id in the roadmap of this repository, or `<owner/name>:<id>` for one of another; `none` for those of no milestone, `unknown` for those nobody can say it of. Several times for several
    #[arg(long, value_name = "MILESTONE_ID", value_parser = crate::cli::trimmed)]
    pub milestone: Vec<String>,
    /// Only the open works that are ready to start: no standing block, wait or open question
    #[arg(long)]
    pub ready: bool,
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

/// Of a call that waits for a canon server.
#[derive(Debug, Clone, Args)]
pub struct WaitArgs {
    /// Fail at once when the canon server is away for a moment (default: try again for 5 minutes)
    #[arg(long)]
    pub no_wait: bool,
}

#[derive(Debug, Args)]
pub struct WorkClaimArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    #[command(flatten)]
    pub wait: WaitArgs,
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
    pub wait: WaitArgs,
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
    /// Why, in one line, for whoever takes it next
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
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
    /// Target stage id of a staged work (defaults to the work's active stage)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub stage: Option<String>,
    /// Path to a JSON receipt verified against the target stage's `require_receipt_schema` and sealed with SHA-256
    #[arg(long, value_name = "PATH")]
    pub receipt: Option<PathBuf>,
    /// Actor who commissioned this stage hand-over; required when the target stage sets `require_work_order`
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub commissioned_by: Option<String>,
    /// Commissioning work-order reference for this stage hand-over
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub order_ref: Option<String>,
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
    pub wait: WaitArgs,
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
    pub wait: WaitArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum WaitKindArg {
    Due,
    Work,
    Release,
    Window,
    Person,
    #[value(name = "deploy-window")]
    DeployWindow,
    Other,
}

impl From<WaitKindArg> for canon_model::work_event::WaitKind {
    fn from(arg: WaitKindArg) -> Self {
        match arg {
            WaitKindArg::Due => Self::Due,
            WaitKindArg::Work => Self::Work,
            WaitKindArg::Release => Self::Release,
            WaitKindArg::Window => Self::Window,
            WaitKindArg::Person => Self::Person,
            WaitKindArg::DeployWindow => Self::DeployWindow,
            WaitKindArg::Other => Self::Other,
        }
    }
}

#[derive(Debug, Args)]
pub struct WorkWaitArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// What it waits for (defaults to `due date` when `--wait-kind due` is given)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub on: Option<String>,
    /// Structured kind of wait (`due`, `work`, `release`, `window`, `person`, `deploy-window`, `other`)
    #[arg(long, value_enum, value_name = "KIND")]
    pub wait_kind: Option<WaitKindArg>,
    /// Where that stands: `<owner/repo>#<N>`, `<owner/repo>@<semver>`, a work id, a link, or a ticket
    #[arg(long = "ref", value_name = "TEXT")]
    pub reference: Option<String>,
    /// More about it in one line (required for `window` and explicit `other`)
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    /// When it ends at the latest (required for `due` and `window`); from then on `works list` says that it is over
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub until: Option<chrono::DateTime<chrono::Utc>>,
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
pub struct WorkSettleReleasedArgs {
    /// Repository whose release shipped (`<owner>/<name>`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub release_repo: String,
    /// Released semantic version (such as `0.78.0` or `v0.78.0`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub release_version: String,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// `works block`.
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
    /// The result of a deliverable, `<row>=<commit>`, `<row>=<file>`, `<row>=evidence:<id>` or `<row>=decision:<reference>`; in a repository without code `<row>=<owner/name>#<number>`, a commit or an address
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
    /// Narrative summary of what changed (repeatable; must describe the change in prose, not a bare ref or file path)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub what_changed: Vec<String>,
    /// Where the changes were verified (commit, file path, `evidence:<id>`, URL, or structured runtime location; omitted marks entries as inferred/unverified)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub verified_at: Option<String>,
    /// Observation boundary where verification occurred (`user-live`, `deploy-shape`, `repo-test`, `internal-metric`)
    #[arg(long, value_enum, value_name = "KIND")]
    pub observation_surface: Option<ObservationSurfaceArg>,
    /// Commit SHA or bundle digest against which the verification was performed
    #[arg(long, value_name = "REV", value_parser = crate::cli::trimmed)]
    pub basis_rev: Option<String>,
    /// Command executed during verification
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub verify_command: Option<String>,
    /// Exit code returned by the verification command
    #[arg(long, value_name = "N")]
    pub verify_exit_code: Option<i32>,
    /// Short excerpt of output from the verification command
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub verify_output: Option<String>,
    /// Run a verification command locally in the repository root, capture its exit code and output, and seal an execution receipt SHA-256 (local CLI only)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub run_verify: Option<String>,
    /// Record a non-convergence escalation instead of faking `Done` when a verification gate repeatedly fails (pair with `--attempts` and `--escalated-to`)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub non_convergence: Option<String>,
    /// Number of verification attempts made before escalating under `--non-convergence` (at least 1)
    #[arg(long, value_name = "N")]
    pub attempts: Option<u32>,
    /// Target ticket, owner, or channel escalated to under `--non-convergence`
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub escalated_to: Option<String>,
    /// Accounting for a requested demand (`<demand>=<status>[:<summary>]`, `<demand>=deferred:<to>:<reason>`, or `<demand>=dropped:<reason>`)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub requested: Vec<String>,
    /// Unmet, deferred, or dropped item disclosed at close (`<what>`, `open:<what>`, `deferred:<what>:<to>:<reason>`, or `dropped:<what>:<reason>`)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub unmet: Vec<String>,
    /// Explicit reason when the work intentionally made no changes (alternative to `--what-changed`)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub no_change_reason: Option<String>,
    /// JSON file supplying structured `requested`, `changed`, `unmet`, and `no_change_reason` entries
    #[arg(long, value_name = "PATH")]
    pub closing_report: Option<PathBuf>,
    /// Path to a JSON close receipt verified against the work profile's `require_close_receipt_schema` and sealed with SHA-256
    #[arg(long, value_name = "PATH")]
    pub receipt: Option<PathBuf>,
    /// The number of your hold (default: the hold this actor and session have)
    #[arg(long, value_name = "N")]
    pub number: Option<u32>,
    /// Actual active hands-on minutes spent on this work
    #[arg(long, value_name = "N")]
    pub actual_active_min: Option<u32>,
    /// Actual subagent execution minutes attributed to this work
    #[arg(long, value_name = "N")]
    pub actual_subagent_min: Option<u32>,
    /// Total actual wait minutes spent on this work
    #[arg(long, value_name = "N")]
    pub actual_wait_min: Option<u32>,
    /// Portion of wait minutes caused by machine or tool execution (builds, CI, sandboxes)
    #[arg(long, value_name = "N")]
    pub machine_wait_min: Option<u32>,
    /// Portion of wait minutes caused by external or human blocks
    #[arg(long, value_name = "N")]
    pub blocked_wait_min: Option<u32>,
    /// Whether wait time was split into machine and blocked components (`split` or `unsplit`)
    #[arg(long, value_enum, value_name = "STATUS")]
    pub wait_split_status: Option<WaitSplitStatusArg>,
    /// Input tokens consumed by this work
    #[arg(long, value_name = "N", value_parser = crate::cli::safe_min0)]
    pub tokens_in: Option<u64>,
    /// Total tokens consumed by this work
    #[arg(long, value_name = "N", value_parser = crate::cli::safe_min0)]
    pub tokens_total: Option<u64>,
    /// How token usage was attributed to this work (`direct` or `session_prorata`)
    #[arg(long, value_enum, value_name = "NAME")]
    pub attribution_method: Option<AttributionMethodArg>,
    /// Primary reason actual duration diverged from the raw estimate
    #[arg(long, value_enum, value_name = "NAME")]
    pub variance_reason: Option<VarianceReasonArg>,
    /// The change whose started workflow covers this work (`<slug>`, or `<owner>/<repo>:<slug>` for a change in another covered repository; also resolved from linked pull requests, evidence, or `changes#` targets)
    #[arg(long, value_name = "CHANGE_ID", value_parser = crate::works::close::parse_change_ref)]
    pub change: Option<crate::works::close::WorkChangeRef>,
    #[command(flatten)]
    pub key: KeyArgs,
    #[command(flatten)]
    pub wait: WaitArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum WaitSplitStatusArg {
    Split,
    Unsplit,
}

impl From<WaitSplitStatusArg> for canon_model::work_event::WaitSplitStatus {
    fn from(arg: WaitSplitStatusArg) -> Self {
        match arg {
            WaitSplitStatusArg::Split => Self::Split,
            WaitSplitStatusArg::Unsplit => Self::Unsplit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum AttributionMethodArg {
    Direct,
    #[value(name = "session_prorata")]
    SessionProrata,
}

impl From<AttributionMethodArg> for canon_model::work_event::AttributionMethod {
    fn from(arg: AttributionMethodArg) -> Self {
        match arg {
            AttributionMethodArg::Direct => Self::Direct,
            AttributionMethodArg::SessionProrata => Self::SessionProrata,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum VarianceReasonArg {
    #[value(name = "scope_change")]
    ScopeChange,
    #[value(name = "upstream_blocked")]
    UpstreamBlocked,
    #[value(name = "review_rework")]
    ReviewRework,
    #[value(name = "env_failure")]
    EnvFailure,
    #[value(name = "under_estimated")]
    UnderEstimated,
}

impl From<VarianceReasonArg> for canon_model::work_event::VarianceReason {
    fn from(arg: VarianceReasonArg) -> Self {
        match arg {
            VarianceReasonArg::ScopeChange => Self::ScopeChange,
            VarianceReasonArg::UpstreamBlocked => Self::UpstreamBlocked,
            VarianceReasonArg::ReviewRework => Self::ReviewRework,
            VarianceReasonArg::EnvFailure => Self::EnvFailure,
            VarianceReasonArg::UnderEstimated => Self::UnderEstimated,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ObservationSurfaceArg {
    #[value(name = "user-live")]
    UserLive,
    #[value(name = "deploy-shape")]
    DeployShape,
    #[value(name = "repo-test")]
    RepoTest,
    #[value(name = "internal-metric")]
    InternalMetric,
}

impl From<ObservationSurfaceArg> for canon_model::work_event::ObservationSurface {
    fn from(arg: ObservationSurfaceArg) -> Self {
        match arg {
            ObservationSurfaceArg::UserLive => Self::UserLive,
            ObservationSurfaceArg::DeployShape => Self::DeployShape,
            ObservationSurfaceArg::RepoTest => Self::RepoTest,
            ObservationSurfaceArg::InternalMetric => Self::InternalMetric,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum RevalidationVerdictArg {
    Confirmed,
    Refined,
    Downgraded,
    Evicted,
}

impl From<RevalidationVerdictArg> for canon_model::work_event::RevalidationVerdict {
    fn from(arg: RevalidationVerdictArg) -> Self {
        match arg {
            RevalidationVerdictArg::Confirmed => Self::Confirmed,
            RevalidationVerdictArg::Refined => Self::Refined,
            RevalidationVerdictArg::Downgraded => Self::Downgraded,
            RevalidationVerdictArg::Evicted => Self::Evicted,
        }
    }
}

#[derive(Debug, Args)]
pub struct WorkVerifyArgs {
    /// The closed work to revalidate: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Verdict of revalidation (`confirmed`, `refined`, `downgraded`, `evicted`)
    #[arg(long, value_enum, value_name = "VERDICT")]
    pub verdict: RevalidationVerdictArg,
    /// Concrete note describing what was checked and observed
    #[arg(long, value_name = "TEXT")]
    pub note: String,
    /// Commit SHA or bundle digest inspected during revalidation
    #[arg(long, value_name = "REV", value_parser = crate::cli::trimmed)]
    pub basis_rev: Option<String>,
    /// Where revalidation was performed (commit, file path, `evidence:<id>`, URL, or structured runtime location)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub verified_at: Option<String>,
    /// Observation boundary where revalidation occurred
    #[arg(long, value_enum, value_name = "KIND")]
    pub observation_surface: Option<ObservationSurfaceArg>,
    /// Whether callers or calling sites of the changed interface were also inspected
    #[arg(long)]
    pub callers_checked: bool,
    /// Command executed during revalidation
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub verify_command: Option<String>,
    /// Exit code of the revalidation command
    #[arg(long, value_name = "N")]
    pub verify_exit_code: Option<i32>,
    /// Short excerpt of output from the revalidation command
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub verify_output: Option<String>,
    /// Run a verification command locally in the repository root, capture its exit code and output, and seal an execution receipt SHA-256 (local CLI only)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub run_verify: Option<String>,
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
pub struct WorkReportArgs {
    /// Include works closed at or after this RFC 3339 timestamp or duration (`24h`, `7d`, `2026-12-30T00:00:00Z`)
    #[arg(long, value_parser = crate::board::parse_since_shape_only, value_name = "TIMESTAMP")]
    pub since: Option<String>,
    /// Include works closed at or before this RFC 3339 timestamp
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub until: Option<chrono::DateTime<chrono::Utc>>,
    /// Filter to works answering one of these directives (repeatable)
    #[arg(long, value_name = "N")]
    pub directive: Vec<String>,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorkCheckDispatchArgs {
    /// The work: its id, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Target actor id to check against the work's active (or named) stage role
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub receiver: String,
    /// Specific stage id to check (defaults to the work's active stage)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub stage: Option<String>,
    /// Directive id(s) to check for conflicting open works targeting `directive:<id>` (repeatable)
    #[arg(long, value_name = "N")]
    pub directive: Vec<String>,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorkCheckDirectiveArgs {
    /// Directive id(s) to check for conflicting open works targeting `directive:<id>` (repeatable)
    #[arg(long, value_name = "N")]
    pub directive: Vec<String>,
    /// Target actor id to check against existing open works for the directive(s)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub receiver: String,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorkCalibrateArgs {
    /// External TSV file of historical estimates and actuals to calibrate alongside closed works
    #[arg(long, value_name = "FILE")]
    pub actuals_tsv: Option<PathBuf>,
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
    /// Forget first what the database has of this repository, its holds and drafts too: for one that was made anew
    #[arg(long)]
    pub afresh: bool,
    #[command(flatten)]
    pub repo: RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorksImportArgs {
    /// The works: a text file with one JSON object a line
    #[arg(long, value_name = "PATH")]
    pub file: PathBuf,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[command(flatten)]
    pub author: AuthorArgs,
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
