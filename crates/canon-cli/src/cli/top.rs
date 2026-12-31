//! Arguments of the top-level leaf commands (`canon init`, `canon query`, ...).

use canon_model::envelope::RecordKind;
use canon_model::{ChangeId, RegimeKey, RoleId, SubjectId};
use chrono::{DateTime, Utc};
use clap::Args;
use std::path::PathBuf;

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Directory to set up (used as-is)
    #[arg(long, default_value = ".", value_name = "DIR")]
    pub repo: PathBuf,
    /// Do not write or refresh the canon block in AGENTS.md
    #[arg(long)]
    pub no_agents_md: bool,
    /// Level of the starter .canon/policy.yaml
    #[arg(long, value_enum, value_name = "LEVEL", default_value = "strict")]
    pub policy: Option<crate::policy_level::PolicyLevel>,
    /// Do not write the starter .canon/policy.yaml
    #[arg(long)]
    pub no_policy: bool,
    /// A harness to install the canon skill for, without asking (repeatable, once per name): `claude`, `codex`, `omp` or `pi`. Omitted, and no `--no-harness`: the detected harnesses
    #[arg(long, value_name = "NAME", value_parser = clap::builder::PossibleValuesParser::new(crate::skills::harness_option_names()))]
    pub harness: Vec<String>,
    /// Install the canon skill for no harness: records an empty `skills.providers`
    #[arg(long)]
    pub no_harness: bool,
    /// Language the briefs are written in (`en`, `ko`, `ja`, or any tag: `en` headings, structure rules only); recorded as `language:` in canon.yaml
    #[arg(long, value_name = "TAG")]
    pub language: Option<String>,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct InitCheckArgs {
    /// Directory whose canon.yaml to validate (used as-is)
    #[arg(long, default_value = ".", value_name = "DIR")]
    pub repo: PathBuf,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct MigrateArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub safety: crate::cli::SafetyArgs,
    /// With --commit, record the human's answer to a plan that re-binds `Approved:` lines or moves the policy into `lint` on their behalf: the tool they were asked with (`ask`, `AskUserQuestion`, `chat`); an agent role may commit such a plan only with it
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub relayed_via: Option<String>,
    /// With --relayed-via, where the human answered (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>` like `issue:123`, or an `https://` URL): required for relayed commits
    #[arg(long, value_name = "REF", value_parser = crate::relay::parse_relay_ref)]
    pub relay_ref: Option<String>,
    /// With --relayed-via, the agent's actor id (default: the CANON_ACTOR environment variable)
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    /// Who approves the plan: required to commit one that moves the policy into `lint`, and with --relayed-via
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: Option<String>,
    /// With --approver, what they said; with --relayed-via, their answer as they gave it
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    /// Roll back an unfinished (or uncommitted) 0.58b migration using `.canon/migrate/journal.json`
    #[arg(long)]
    pub abort: bool,
    /// Remove the retained pre-migration `.canon/migrate/progress.db.before` backup after verifying the cutover
    #[arg(long)]
    pub prune_backup: bool,
    /// After `git revert <migration commit>`, restore owned pre-migration rows in `.canon/progress.db` from `.canon/migrate/progress.db.before`
    #[arg(long)]
    pub restore_progress: bool,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct MigrateRevertArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub safety: crate::cli::SafetyArgs,
    /// The backup directory to restore
    #[arg(long, value_name = "DIR")]
    pub backup: Option<PathBuf>,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct StatusArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
    /// With --json, keep only these members of the report (comma-separated field paths; `canon schema status --json` lists them under outputs[].fields.paths)
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
}

#[derive(Debug, Args)]
pub struct BoardArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
    /// With --json, keep only these members of the board report (comma-separated field paths; `canon schema board --json` lists them under outputs[].fields.paths)
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
    /// Additional directive numbers to evaluate and include alongside those referenced by works and milestones (repeatable)
    #[arg(long = "directives", value_name = "N")]
    pub directives: Vec<String>,
    /// Period window start for delta and burn-up reporting: an RFC 3339 date (`2026-12-23`), date-time (`2026-12-23T00:00:00Z`), or relative shorthand (`7d`, `14d`, `24h`)
    #[arg(long, value_name = "TIMESTAMP", value_parser = crate::board::parse_since_shape_only)]
    pub since: Option<String>,
    /// Aggregate a portfolio board across multiple repositories (comma-separated or repeatable: local paths in local mode, or `<owner>/<name>` names against a canon server)
    #[arg(long = "repos", value_name = "REPO", value_delimiter = ',', value_parser = crate::cli::trimmed)]
    pub repos: Vec<String>,
}

#[derive(Debug, Args)]
pub struct ContextArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
    /// With --json, keep only these sections of the surface (comma-separated field paths; `canon schema context --json` lists them under outputs[].fields.paths)
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
}

#[derive(Debug, Args)]
pub struct FormatArgs {
    /// Corpus directory, e.g. a consumer repo's spec/ directory (default: every configured specs.roots[] entry). A relative path resolves under --repo when given, else the current directory
    #[arg(value_name = "DIR")]
    pub dir: Option<PathBuf>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct RetrieveArgs {
    /// Role scope; with --regime must equal its leading segment
    #[arg(long = "for-role", value_name = "ROLE", value_parser = crate::retrieve::parse_role)]
    pub for_role: RoleId,
    /// Full regime key (<role>/<repo>/<area>/<hash>); mutually exclusive with --domain/--subject
    #[arg(long, value_parser = crate::retrieve::parse_regime, value_name = "KEY")]
    pub regime: Option<RegimeKey>,
    /// Derive the regime from a domain slug; mutually exclusive with --regime
    #[arg(long, value_name = "NAME")]
    pub domain: Option<String>,
    /// Narrow --domain to one subject_id; requires --domain, mutually exclusive with --regime
    #[arg(long = "subject", value_parser = crate::retrieve::parse_subject, value_name = "SUBJECT_ID")]
    pub subject_id: Option<SubjectId>,
    /// Cap on the guidance items returned
    #[arg(long = "top", id = "top", value_name = "N", default_value = "5", value_parser = crate::cli::safe_min1_usize)]
    pub limit: Option<usize>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct QueryArgs {
    /// Record kind to read (e.g. work_event, strategy_item)
    #[arg(long, value_parser = crate::query::kind_parser(), value_name = "KIND")]
    pub kind: RecordKind,
    /// Only records with at >= <since>: an RFC 3339 date (`2030-01-01`, UTC midnight), date-time (`2030-01-01T10:00:00Z`), or relative shorthand (`7d`, `24h`, `2w`)
    #[arg(long, value_parser = crate::board::parse_since_shape_only, value_name = "TIMESTAMP")]
    pub since: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
    /// Project a plugin's overlay fields onto each record (fail-soft)
    #[arg(long = "plugin", value_name = "PLUGIN_ID")]
    pub plugin_id: Option<String>,
    /// Every version of the kind, the ledger's and the archive's, oldest first, instead of the current records
    #[arg(long)]
    pub history: bool,
    /// Scope --kind change/task/change_state/review to one ChangeId (other kinds exit 2)
    #[arg(long = "change", value_parser = crate::query::parse_change_id, value_name = "CHANGE_ID")]
    pub change_id: Option<ChangeId>,
    /// Scope --kind change/task/subject by status field; for --kind change_state one of deferred, dropped, reopened, approved; for --kind scenario_state one of retired, superseded (other kinds exit 2)
    #[arg(long, value_name = "STATUS")]
    pub status: Option<String>,
    /// Scope --kind subject by domain (other kinds exit 2)
    #[arg(long, value_name = "NAME")]
    pub domain: Option<String>,
    /// Permit sensitive query output only when policy explicitly allows it
    #[arg(long)]
    pub include_sensitive: bool,
    /// Return at most this many records per page, `--cursor` to continue, `--all` for every record
    #[command(flatten)]
    pub page: crate::paging::PageFlags,
    /// With --json, keep only these members of each record (comma-separated field paths; `canon schema query --json` lists them under outputs[].fields.paths)
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
}

#[derive(Debug, Args)]
pub struct SearchArgs {
    /// The text to find in records, brief sections and scenario text (works are found by `canon works search`): read as it is typed, so quotes and words such as AND are not syntax. Korean and any other text is found from three characters; a shorter text is found as a part of a node's text, in id order
    #[arg(value_name = "TEXT")]
    pub text: String,
    /// Keep only nodes of this kind among the hits (repeatable): a record kind, or `brief` for a brief section or flow step; the neighbors of the hits are of any kind
    #[arg(long = "node-kind", id = "node-kind", value_name = "KIND", value_parser = clap::builder::PossibleValuesParser::new(crate::search::kind_names()))]
    pub kind: Vec<String>,
    /// How many edges away from a hit its neighbors are listed (0: none)
    #[arg(long, value_name = "N", default_value_t = 1)]
    pub expand: u32,
    /// The most hits to list, best first (there is no next page)
    #[arg(long = "top", id = "top", value_name = "N", default_value_t = 20, value_parser = crate::cli::safe_min1)]
    pub limit: u64,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct TraceArgs {
    /// A review id (26 characters, or 8 or more digits of its short number), a commit sha (7 to 40 hex digits, the first characters are enough) or a finding key (`<change>_<round>_<seq>`, as `canon query --kind finding` shows it)
    #[arg(value_name = "TRACE_ID")]
    pub trace: String,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ExportArgs {
    /// The record kind to export
    #[arg(long, value_parser = crate::query::kind_parser(), value_name = "KIND")]
    pub kind: RecordKind,
    /// Only records strictly before this time: an RFC 3339 date (`2030-01-01`, UTC midnight) or date-time (`2030-01-01T10:00:00Z`)
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub before: Option<DateTime<Utc>>,
    /// Only records at or after this time: an RFC 3339 date (`2030-01-01`, UTC midnight) or date-time (`2030-01-01T10:00:00Z`)
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub after: Option<DateTime<Utc>>,
    /// Write the manifest to this file (mode 0600) instead of stdout
    #[arg(long = "output", value_name = "FILE")]
    pub output: Option<PathBuf>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
    /// Include records marked sensitive (only when policy explicitly allows it)
    #[arg(long)]
    pub include_sensitive: bool,
    #[command(flatten)]
    pub page: crate::paging::PageFlags,
    /// Keep only these members of the answer this call prints (comma-separated field paths): of each exported record in the manifest, of the written answer with --json and --output, of the preview with --dry-run; `canon schema export --json` lists the paths per output
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
}

#[derive(Debug, Args)]
pub struct PurgeArgs {
    /// The record kind to purge: run or trajectory
    #[arg(long, value_parser = crate::query::purge_kind_parser(), value_name = "KIND")]
    pub kind: canon_model::envelope::RecordKind,
    /// Remove records strictly before this time: an RFC 3339 date (`2030-01-01`, UTC midnight) or date-time (`2030-01-01T10:00:00Z`)
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub before: DateTime<Utc>,
    #[command(flatten)]
    pub safety: crate::cli::SafetyArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct DashboardArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    /// Snapshot dir to serve (default: regenerated fresh each run)
    #[arg(long, value_name = "DIR")]
    pub snapshot: Option<PathBuf>,
    /// Local port to bind (0 = OS-assigned free port)
    #[arg(long, default_value_t = 4173, value_name = "N")]
    pub port: u16,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SelftestArgs {
    /// Run only this suite (default: every suite)
    #[arg(long, value_name = "NAME", value_parser = clap::builder::PossibleValuesParser::new(crate::selftest::SUITE_NAMES.iter().copied()))]
    pub suite: Option<String>,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SchemaArgs {
    /// Command path, e.g. `evidence add` (omit to list every command)
    pub path: Vec<String>,
    #[arg(from_global)]
    pub json: bool,
    /// Print the JSON Schemas the command's refs reach, its `Input` and the `rejects` of its validators, instead of its call surface (needs a command path)
    #[arg(long)]
    pub schemas: bool,
    /// Print every error code any command can emit, with its meaning and reasons, instead of a command
    #[arg(long)]
    pub errors: bool,
    /// Show one error code: its meaning, exit, retryable, fix and reasons (an unknown code, or a code that is only a warning, exits 2)
    #[arg(long, value_name = "CODE")]
    pub error: Option<String>,
    /// Print every warning code, with its meaning, instead of a command
    #[arg(long)]
    pub warnings: bool,
    /// Show one warning code: its meaning and fix (an unknown code exits 2)
    #[arg(long, value_name = "CODE")]
    pub warning: Option<String>,
}

/// The shells `canon completion` writes a script for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
}

#[derive(Debug, Args)]
pub struct CompletionArgs {
    /// Shell to write the completion script for
    #[arg(value_enum, value_name = "SHELL")]
    pub shell: CompletionShell,
    #[arg(from_global)]
    pub json: bool,
}
