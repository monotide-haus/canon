//! `canon changes` — the clap tree of the group.

use canon_model::{ChangeId, SubjectId};
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum ChangeCommand {
    /// Write .canon/changes/<slug>/brief.md, import it, and adopt it into a subject
    #[command(name = "create")]
    New(ChangeNewArgs),
    /// Set an approved change aside for now (a human's decision: needs a reason, a reference and the approver); `canon changes reopen` brings it back
    #[command(after_help = "\
Examples:
  canon changes defer canon-0-41-ci-nextest --reason 'the offline job is over budget' \\
      --ref https://example.com/pull/147 --approver Ana
  canon changes defer add-login --reason 'waiting on the vendor' --ref 'chat 2026-11-16' \\
      --approver Ana --relayed-via ask --relay-ref issue:1 --actor impl-1 --as orchestrator

Records the decision as a `change_state` record (read it with `canon query --kind
change_state`, find it with `canon search`). A deferred change reads as if it were not on
its subjects' change lists: `gate check`, `status` and the ship and reopen guards stop
asking for it, and the scenarios only it made (flow-tagged `@flow:<change>.*`, created after
its brief was first committed) are set aside. The change's brief, evidence, reviews and
findings stay; a warning (CHANGE_RECORDS_KEPT) counts the records kept. Deferral does not
expire.

Human only, like `briefs approve`: an agent role is refused (ACTOR_DENIED) unless it relays
the human's explicit answer with --relayed-via (and --actor, or CANON_ACTOR), which the record
keeps; `approval: { relay: deny }` in canon.yaml refuses that too. --reason is the human's
words, one line; give --ref once per reference a reader can open (a link, a commit, a file,
the date of a conversation).

Refused (CHANGE_CONFLICT, nothing written): `SHIPPED` for a change that already shipped (write
a new change that removes the behavior), `CLOSED` for a change already deferred or dropped with
other values (the same call again is `unchanged`). CHANGE_NOT_FOUND for a change with no
record. Not destructive: nothing is deleted, so there is no --commit.")]
    Defer(ChangeCloseArgs),
    /// Give up an approved change for good (a human's decision: needs a reason, a reference and the approver); it is never brought back
    #[command(after_help = "\
Examples:
  canon changes drop add-cart --reason 'the owner chose another design' \\
      --ref https://example.com/issues/42 --approver Ana
  canon changes drop add-cart --reason 'the owner chose another design' --ref 'chat 2026-11-16' \\
      --approver Ana --relayed-via ask --relay-ref issue:1 --actor impl-1 --as orchestrator

The same as `canon changes defer`, with state `dropped`: options, human-only rule, refusals,
warning and report. A deferred change can be dropped. A dropped change takes no other state
and the same call again is `unchanged`; any other call is CHANGE_CONFLICT (CLOSED). To bring
the work back, write a new change (`canon changes create`) and name the dropped one in its
`Source:`.")]
    Drop(ChangeCloseArgs),
    /// Bring a deferred change back (a human's decision); the old approval is void and the brief needs a new one
    #[command(after_help = "\
Examples:
  canon changes reopen add-login --reason 'the vendor answered' --approver Ana
  canon changes reopen add-login --reason 'the vendor answered' --ref 'chat 2026-11-20' \\
      --approver Ana --relayed-via ask --relay-ref issue:1 --actor impl-1 --as orchestrator

Only a deferred change reopens (CHANGE_CONFLICT with reason DROPPED for a dropped one, whose
hint says to write a new change; NOT_DEFERRED for a change that is not deferred). The change
returns to its subjects' change lists and the scenarios it set aside are required again. An
`Approved:` line older than the reopening is not an approval: `status` says the approval is
stale, and `canon briefs approve` writes a new line even for the same name and answer.
Human only, like `canon changes defer`; --ref is optional here. This reopens a change; to
reopen a shipped subject use `canon subjects move --to verifying`.")]
    Reopen(ChangeReopenArgs),
    /// Read a whole change: brief, approval, reviews, findings, evidence, files and links, each present, missing or unreadable
    #[command(
        after_help = "Examples:\n  canon changes get add-login --json\n\n`complete` is false when any part is there and cannot be read: ask again, and do not judge. Freshness is for the commit\n`--rev` names (default: the code as it is now)."
    )]
    Get(ChangeGetArgs),
    /// Read changes whole: every one, or those linked to a pull request
    #[command(
        after_help = "Examples:\n  canon changes list --json\n  canon changes list --pull-request acme/widget#57 --rev 4f2a91c0d3b5e6a7f8091a2b3c4d5e6f70819203 --json"
    )]
    List(ChangeListArgs),
    /// Put a pull request, branch or commit URL on a change, or say which change replaced it; adding it again updates it
    #[command(after_help = "\
Examples:
  canon changes link add-login --url https://github.com/acme/widget/pull/57 --actor impl-1 --session 0f3a9c
  canon changes link add-login --replaced-by add-passkeys --reason 'the passkey brief replaces its sign-in' --actor impl-1 --session 0f3a9c

--replaced-by records that the other change replaced this one, with --reason. `canon changes get`, `list` and `status` show it
on both changes. Nothing else moves: the approval stands, `gate check` judges the replaced change as before, and closing it
is a person's decision (`canon changes drop`).

Refused (nothing written): CHANGE_NOT_FOUND for a change that is not there; CHANGE_CONFLICT with reason SELF_REPLACE for the
change itself, or CYCLE when the other change was already replaced by this one, directly or through others.")]
    Link(ChangeLinkArgs),
    /// Take a link off a change
    #[command(
        after_help = "Examples:\n  canon changes unlink add-login --url https://github.com/acme/widget/pull/57 --actor impl-1 --session 0f3a9c\n  canon changes unlink add-login --replaced-by add-passkeys --actor impl-1 --session 0f3a9c"
    )]
    Unlink(ChangeUnlinkArgs),
}

/// The flags of `changes get`.
#[derive(Debug, Args)]
pub struct ChangeGetArgs {
    /// The change to read
    #[arg(id = "id", value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub change_id: ChangeId,
    /// The commit whose code freshness is judged for, by its full id, in the place of HEAD and the working tree: read from git, so it need not be checked out
    #[arg(long, value_name = "REV", value_parser = crate::gate::parse_commit)]
    pub rev: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `changes list`.
#[derive(Debug, Args)]
pub struct ChangeListArgs {
    /// Only the changes linked to this pull request: `<owner>/<name>#<number>`, its URL, or a bare number (refused when pull requests of more than one repository are linked under it). Links with that number in another repository are listed as not counted
    #[arg(long, value_name = "PULL_REQUEST", value_parser = crate::links::parse_pull_request)]
    pub pull_request: Option<crate::links::PullRequestRef>,
    /// The commit whose code freshness is judged for, by its full id, in the place of HEAD and the working tree: read from git, so it need not be checked out
    #[arg(long, value_name = "REV", value_parser = crate::gate::parse_commit)]
    pub rev: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub page: crate::paging::PageFlags,
    #[arg(from_global)]
    pub json: bool,
}

/// What a link names: a URL or a change, exactly one.
#[derive(Debug, Args)]
pub struct LinkTarget {
    /// The URL of a pull request, a branch or a commit
    #[arg(long, value_name = "URL")]
    pub url: Option<String>,
    /// The change that replaced this one
    #[arg(long, value_name = "CHANGE_ID", value_parser = crate::subject::parse_change_id)]
    pub replaced_by: Option<ChangeId>,
}

/// The flags of `changes link`.
#[derive(Debug, Args)]
pub struct ChangeLinkArgs {
    /// The change
    #[arg(id = "id", value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub change_id: ChangeId,
    #[command(flatten)]
    pub target: LinkTarget,
    /// With --replaced-by, why that change replaced this one (one line)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
    #[command(flatten)]
    pub author: crate::cli::AuthorArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `changes unlink`.
#[derive(Debug, Args)]
pub struct ChangeUnlinkArgs {
    /// The change
    #[arg(id = "id", value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub change_id: ChangeId,
    #[command(flatten)]
    pub target: LinkTarget,
    #[command(flatten)]
    pub author: crate::cli::AuthorArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ChangeNewArgs {
    /// The change's slug (its change_id)
    #[arg(long = "id", id = "id", value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub slug: ChangeId,
    /// The existing subject to adopt the change under
    #[arg(long = "subject", value_parser = crate::subject::parse_subject_id, value_name = "SUBJECT_ID")]
    pub subject_id: SubjectId,
    /// `feature` (default): the PRD brief. `chore`: a short brief for work that
    /// changes how the subject is built or kept, never what it does. `fix`: a
    /// short brief for bug fixes (Problem, Fix, Verification) with no user-flow boilerplate
    #[arg(long, default_value = "feature", value_parser = crate::brief_template::kind_parser(), value_name = "CHANGE_KIND")]
    pub change_kind: crate::brief_template::ChangeKind,
    /// The change's title (also its brief's summary)
    #[arg(long, value_name = "TEXT")]
    pub title: String,
    #[command(flatten)]
    pub author: crate::cli::AuthorArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `changes defer` and `changes drop`.
#[derive(Debug, Args)]
pub struct ChangeCloseArgs {
    /// The change to close (it must have a record)
    #[arg(id = "id", value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub change_id: ChangeId,
    /// Why, in the human's words (one line)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    /// What a reader can open to see why: a link, a commit, a file, the date of a conversation (one line; once per reference, at least one)
    #[arg(long = "ref", value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub refs: Vec<String>,
    /// Who decided (the human, not the agent)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: String,
    /// Record the human's answer on their behalf: the tool they were asked with (`ask`, `AskUserQuestion`, `chat`); an agent role may run the call only with it
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub relayed_via: Option<String>,
    /// With --relayed-via, where the human answered (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>` like `issue:123`, or an `https://` URL): required for relayed decisions
    #[arg(long, value_name = "REF", value_parser = crate::relay::parse_relay_ref)]
    pub relay_ref: Option<String>,
    /// With --relayed-via, the agent's actor id (default: the CANON_ACTOR environment variable)
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `changes reopen`: those of [`ChangeCloseArgs`], with `--ref` optional.
#[derive(Debug, Args)]
pub struct ChangeReopenArgs {
    /// The deferred change to bring back
    #[arg(id = "id", value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub change_id: ChangeId,
    /// Why, in the human's words (one line)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    /// What a reader can open to see why: a link, a commit, a file, the date of a conversation (one line; once per reference)
    #[arg(long = "ref", value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub refs: Vec<String>,
    /// Who decided (the human, not the agent)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: String,
    /// Record the human's answer on their behalf: the tool they were asked with (`ask`, `AskUserQuestion`, `chat`); an agent role may run the call only with it
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub relayed_via: Option<String>,
    /// With --relayed-via, where the human answered (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>` like `issue:123`, or an `https://` URL): required for relayed decisions
    #[arg(long, value_name = "REF", value_parser = crate::relay::parse_relay_ref)]
    pub relay_ref: Option<String>,
    /// With --relayed-via, the agent's actor id (default: the CANON_ACTOR environment variable)
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}
