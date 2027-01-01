//! `canon gate` — the clap tree of the group.

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum GateCommand {
    /// Run the coverage/ledger/staleness/trust checks (0 clean, 1 red, 2 usage)
    Check(GateCheckArgs),
    /// Promote staged records (evidence, findings, divergences) to the committed ledger
    Promote(GatePromoteArgs),
    /// Install the gate hook into .claude/settings.json / .codex/hooks.json
    InstallHooks(GateInstallHooksArgs),
}

#[derive(Debug, Args)]
pub struct GateCheckArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    /// Additionally engage the release-scoped trust check
    #[arg(long)]
    pub release: bool,
    /// Judge only the changes linked to this pull request (`canon changes link`) and the policy: `<owner>/<name>#<number>`, its URL, or a bare number, which is refused when links of several repositories carry it. The verdict is `pass`, `fail`, `unverifiable` (the commit, a linked change, or the pull request diff range for active `workflows.triggers` cannot be read; exit 1) or `none` (no change is linked and no workflow trigger is raised; exit 0). When `--diff` is omitted in a repository with active `workflows.triggers`, the pull request diff range is resolved automatically from git refs or fails closed as `unverifiable`
    #[arg(long, value_name = "PULL_REQUEST", value_parser = crate::links::parse_pull_request)]
    pub pull_request: Option<crate::links::PullRequestRef>,
    /// The commit whose code is judged, by its full id, in the place of HEAD and the working tree: read from git, so it need not be checked out. For a pull request its head commit. One that is not in the repository is `unverifiable`
    #[arg(long, value_name = "REV", value_parser = crate::gate::parse_commit)]
    pub rev: Option<String>,
    /// Git revision range (`<base>..<head>`) whose changed paths activate `workflows.triggers` before shipping
    #[arg(long, value_name = "REF")]
    pub diff: Option<String>,
    /// Active change id to evaluate unconditionally for workflow completion (paired with or independent of `--diff`)
    #[arg(long, value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change: Option<canon_model::ChangeId>,
    #[command(flatten)]
    pub wait: crate::cli::works::WaitArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct GatePromoteArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    /// Promote only this kind of staged record (default: every kind)
    #[arg(long, value_enum, value_name = "KIND")]
    pub kind: Option<PromoteKind>,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct GateInstallHooksArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    /// The hook event name (e.g. PreToolUse, Stop)
    #[arg(long, default_value = "PreToolUse", value_name = "NAME")]
    pub event: String,
    /// Omitted for a matcher-less event
    #[arg(long, value_name = "TEXT")]
    pub matcher: Option<String>,
    /// The command the hook runs
    #[arg(long, default_value = "canon tasks done", value_name = "TEXT")]
    pub command: String,
    /// Hook timeout in seconds
    #[arg(
        long = "hook-timeout",
        id = "hook-timeout",
        default_value_t = 30,
        value_name = "N"
    )]
    pub timeout: u32,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The staged record kinds `gate promote --kind` drains: the closed subset of
/// record kinds that `evidence add`, `findings create`/`findings close` and
/// `divergences add` stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum PromoteKind {
    Evidence,
    Finding,
    Divergence,
}

impl PromoteKind {
    pub fn record_kind(self) -> canon_model::envelope::RecordKind {
        use canon_model::envelope::RecordKind;
        match self {
            PromoteKind::Evidence => RecordKind::Evidence,
            PromoteKind::Finding => RecordKind::Finding,
            PromoteKind::Divergence => RecordKind::Divergence,
        }
    }
}
