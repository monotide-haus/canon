//! `canon directives`: the clap tree of the group.

use clap::{Args, Subcommand};

use crate::cli::works::KeyArgs;
use crate::cli::{AuthorArgs, RepoArgs};
use crate::directives::DirectiveState;
use crate::paging::PageFlags;

#[derive(Debug, Subcommand)]
pub enum DirectiveCommand {
    /// Register an external directive by id and provenance reference (append-only, idempotent by id, never stores directive text)
    #[command(
        after_help = "Examples:\n  canon directives register --id 41 --source-ref chat:msg-1 --actor bot --session s-1\n  canon directives register --id 41~2 --source-ref chat:msg-1 --actor bot --session s-1\n  canon directives register --id 42 --source-ref chat:msg-2 --directive-kind standing --at 2027-01-01T00:00:00Z --actor bot --session s-1\n\nAn id holds no `/`: to register the nth part of a directive (`41/2`), pass `41~2` (matching `directives get`); canon records it as `41/2` so it rolls up under `41`."
    )]
    Register(DirectiveRegisterArgs),
    /// Say of each directive what became of it: its state, the works and the line it stands on, and when it last moved
    #[command(
        after_help = "Examples:\n  canon directives list\n  canon directives list 41 42/1 42/2\n  canon directives list 41 42/1 42/2 --left\n  canon directives list --input numbers.json --all --json\n\nWith no numbers given, lists every registered or known directive newest-first. A long list goes into a\nrequest document, `{\"directives\": [\"41/1\", \"42\"]}`. When explicit numbers are given and the repository\nregisters directives, unregistered ids are reported in `notFound` rather than failing the whole batch.\nA number that ends in `/<n>` is the nth thing a directive asks for.\n`in_work`, `done`, `merged`, `released` and `open` are computed from works and recorded events; `settled`, `answered` and `nothing` come\nfrom `canon directives mark`. `unknown` says that something could not be read."
    )]
    List(DirectiveListArgs),
    /// Show one directive with everything its state stands on: works, line, items, and the things it asks for
    #[command(
        after_help = "Examples:\n  canon directives get 41\n  canon directives get 41~2 --json\n\nAn id holds no `/`: the second thing directive 41 asks for, `41/2`, is `41~2` here, as `directives list` prints it under `id`."
    )]
    Get(DirectiveGetArgs),
    /// Say of a directive what no work can say: which items are what it asks for, that an answer ended it, that completion is verified (`done`), that it is a standing rule (`standing`), that a PR merged or release tag shipped, that there is nothing to do, that a work is excluded or linked, or that it is open again
    #[command(
        after_help = "Examples:\n  canon directives mark 41/1 settled --into design#login --into design#lockout\n  canon directives mark 41/2 answered --decision '#412'\n  canon directives mark 41/2 done --evidence 'acme/app#42' --work w1\n  canon directives mark 41 standing --enforced-by 'lint:no-unwrap'\n  canon directives mark 41/3 nothing --reason 'the page has had it since May'\n  canon directives mark 41/2 open --reason 'the answer leaves out the second screen'\n  canon directives mark 41 exclude-work --work w1 --reason 'unrelated triage work'\n  canon directives mark 41 link-work --work w2 --work-repo acme/app\n  canon directives mark 41 merged --pr 42 --rev aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n  canon directives mark 41 released --tag v1.2.0 --rev aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n\n`settled` turns into `done` by itself once each item was built after this line. The items are of the repository you call it in.\nA line is only ever added: the last one counts."
    )]
    Mark(Box<DirectiveMarkArgs>),
    /// Bulk-import directive-to-work links from a JSON file without mutating closed works (skips duplicates and missing works, reports counts)
    #[command(
        name = "migrate-links",
        after_help = "Examples:\n  canon directives migrate-links --file links.json --dry-run --actor bot --session s-1 --json\n  canon directives migrate-links --file links.json --actor bot --session s-1 --json"
    )]
    MigrateLinks(DirectiveMigrateLinksArgs),
}

#[derive(Debug, Args)]
pub struct DirectiveMigrateLinksArgs {
    /// Path to a JSON file containing `[{\"directive\": \"...\", \"work\": \"...\", \"repository\"?: \"...\", \"reason\"?: \"...\"}]` or `{\"links\": [...]}`
    #[arg(long, value_name = "PATH")]
    pub file: std::path::PathBuf,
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

/// Classification of a registered directive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum DirectiveKindArg {
    #[default]
    Actionable,
    Standing,
}

impl From<DirectiveKindArg> for canon_model::DirectiveKind {
    fn from(kind: DirectiveKindArg) -> Self {
        match kind {
            DirectiveKindArg::Actionable => canon_model::DirectiveKind::Actionable,
            DirectiveKindArg::Standing => canon_model::DirectiveKind::Standing,
        }
    }
}

#[derive(Debug, Args)]
pub struct DirectiveRegisterArgs {
    /// The directive id as its source ledger has it; write `~` for a part separator (e.g. `41~2`, recorded as `41/2`)
    #[arg(long, value_name = "ID", value_parser = crate::cli::trimmed)]
    pub id: String,
    /// Provenance reference where the directive originated (never the directive text)
    #[arg(long, value_name = "REF", value_parser = crate::cli::trimmed)]
    pub source_ref: String,
    /// Classification of the directive: `actionable` (default) or `standing`
    #[arg(long = "directive-kind", value_enum, default_value_t = DirectiveKindArg::Actionable, value_name = "KIND")]
    pub directive_kind: DirectiveKindArg,
    /// RFC 3339 timestamp when the directive was issued (defaults to now)
    #[arg(long, value_name = "TIMESTAMP", value_parser = crate::cli::trimmed)]
    pub at: Option<String>,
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
pub struct DirectiveListArgs {
    /// Optional directive numbers to inspect; when omitted, lists every registered or known directive newest-first
    #[arg(id = "directives", value_name = "N")]
    pub directives: Vec<String>,
    /// Only those in this state: `in_work`, `needs_verification`, `done`, `standing`, `merged`, `released`, `deployed`, `settled`, `answered`, `nothing`, `unknown`, `open`
    #[arg(long, value_enum, value_name = "STATE")]
    pub directive_state: Option<DirectiveState>,
    /// Only directives of this kind (`actionable` or `standing`)
    #[arg(long = "directive-kind", value_enum, value_name = "KIND")]
    pub directive_kind: Option<DirectiveKindArg>,
    /// Only what is left: those that are `open`, `settled`, `needs_verification` or `unknown`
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
#[value(rename_all = "kebab-case")]
pub enum DirectiveMarkArg {
    Settled,
    Answered,
    Done,
    Standing,
    Merged,
    Released,
    Nothing,
    Open,
    ExcludeWork,
    LinkWork,
}

#[derive(Debug, Args)]
pub struct DirectiveMarkArgs {
    /// The number of the directive as its ledger has it, `<number>/<n>` for the nth thing it asks for
    #[arg(id = "directive", value_name = "N")]
    pub directive: String,
    /// `settled` (`--into`), `answered` (`--decision`), `done` (`--evidence`), `standing` (`--enforced-by`), `merged` (`--pr`, `--rev`), `released` (`--tag`, `--rev`), `nothing` (`--reason`), `open` (`--reason`), `exclude-work` (`--work`, `--reason`), or `link-work` (`--work`)
    #[arg(value_enum, value_name = "MARK")]
    pub mark: DirectiveMarkArg,
    /// An item of this repository it is settled into, as `<source>#<item>`; once for each
    #[arg(long, value_name = "ITEM_ID", value_parser = crate::works::items::parse_item_id)]
    pub into: Vec<String>,
    /// The decision, as something that can be opened: `decision:<reference>`, an address, `#<number>`, `<owner/name>#<number>`, a commit or `evidence:<id>`
    #[arg(long, value_name = "REF", value_parser = crate::cli::trimmed)]
    pub decision: Option<String>,
    /// Verifiable completion proof for `done` (PR, commit, URL, file path, or decision reference)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub evidence: Option<String>,
    /// Rule, lint, policy, or document enforcing a `standing` directive
    #[arg(long = "enforced-by", value_name = "REF", value_parser = crate::cli::trimmed)]
    pub enforced_by: Option<String>,
    /// Work id for `done` (optional), `exclude-work` (required), or `link-work` (required)
    #[arg(long, value_name = "WORK_ID")]
    pub work: Option<String>,
    /// Optional repository (`<owner>/<name>`) scoping `--work` for `exclude-work` or `link-work`
    #[arg(long = "work-repo", value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub work_repo: Option<String>,
    /// Why, in one line and your own words. It stays in the records for good, so it is no place for what somebody said
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
    /// Pull request number that merged the change for `merged`
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u64).range(1..))]
    pub pr: Option<u64>,
    /// Git commit SHA for `merged` or `released`
    #[arg(long, value_name = "REV")]
    pub rev: Option<String>,
    /// Release tag name for `released` (e.g. `v1.2.0`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub tag: Option<String>,
    /// Repository (`<owner>/<name>`) where the PR merged or release tag was pushed
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub release_repo: Option<String>,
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
