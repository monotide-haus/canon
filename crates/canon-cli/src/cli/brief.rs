//! `canon briefs` — read, check and approve a change's brief.

use clap::{Args, Subcommand};

use canon_model::ChangeId;

#[derive(Debug, Subcommand)]
pub enum BriefCommand {
    /// Show where the change stands and the next one to three steps; never edits
    #[command(
        after_help = "Examples:\n  canon briefs get\n  canon briefs get add-login --json\n\nThe operand names the change; without it the repo's only live change is read."
    )]
    #[command(name = "get")]
    Show(BriefShowArgs),
    /// Read the brief against the rules: blocker and advisory findings (exit 0 clean, 1 blockers, 2 refused)
    Check(BriefCheckArgs),
    /// Record who wrote the brief as it is now (an author record in the change's `authors.jsonl`); a delegated approval is refused to its authors
    #[command(
        after_help = "Examples:\n  canon briefs attribute add-login --actor planner-1 --session 0f3a9c\n\nAppends `{actor, session, digest, time}` to .canon/changes/<slug>/authors.jsonl when the brief's approval digest\n(without its `Approved:` lines) differs from the last record's, and writes nothing otherwise. Run it after every edit of the\nbrief; `canon changes create` records the first author. `canon briefs approve --delegated` is refused (SELF_APPROVAL) to the\nactor or the session of any record, and (UNATTRIBUTED) while the brief's digest has none. `--actor` and `--session` are\nrequired (INPUT_INVALID without), from the flags or CANON_ACTOR and CANON_SESSION."
    )]
    Attribute(BriefAttributeArgs),
    /// Record the human's approval of the brief, bound to its contract sections; refused while `briefs check` has blockers. With --delegated, the approval the owner delegated in the policy
    #[command(
        after_help = "Examples:\n  canon briefs approve add-login --approver Ana --note 'Go. Ship the failure flow too.'\n  canon briefs approve add-login add-search fix-sync --approver Ana --note 'All three, go.'\n  canon briefs approve add-login --as orchestrator --actor impl-1 --delegated\n  canon briefs approve add-login --as orchestrator --actor impl-1 --delegated --note 'Read it. Matches the design.'\n\nSeveral ids take one name, one answer and one timestamp. Every id is checked\nfirst; one refused id refuses the call (the first refused id's code, with a\ndetail for each) and nothing is\nwritten. Writes `Approved: <who> <when> — \"<words>\" (code tree <id>) (brief sha256:<digest>)` into the\nbrief (the digest covers the brief without its `Approved:` lines; the code tree is the work\ntree's as it is now, uncommitted code included, and is left out outside git or with no commit: a\nchore whose approval saw the code tree that is still the current one asks for no evidence) and, when the\npolicy was never approved, records `canon policy approve` in the same call; a policy\nchanged since its approval stays as it is, for `canon policy approve`. Edit the brief afterwards and it reads as\nnot approved (BRIEF_APPROVAL_STALE) until a human answers again and this\nruns again. Run it only from the human's answer, with their words as --note.\n\n--delegated is the one call an agent makes when the owner delegated the approval in\n.canon/policy.yaml (`delegation:`): canon checks the entry and that the policy is approved. Under\n`requires: clean-plan-review` the brief's latest plan review is an approve by another actor with no\nopen blocker. Under `requires: approver-reading` no review is needed: --note carries your own words,\nand an open review only warns. It then writes\n`Approved: <owner> <when> — \"<words>\" (delegated to <role> <actor> under policy <digest> after review <id>) …`,\nwith `after own reading` when no review was needed. It records no policy approval."
    )]
    Approve(BriefApproveArgs),
    /// List every change's brief: waiting, approved or edited since its approval, and its open findings
    #[command(after_help = "Examples:\n  canon briefs list --json")]
    List(BriefListArgs),
}

/// The flags of `briefs list`.
#[derive(Debug, Args)]
pub struct BriefListArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub page: crate::paging::PageFlags,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `briefs get`.
#[derive(Debug, Args)]
pub struct BriefShowArgs {
    /// The change to read (default: the repo's only live change)
    #[arg(id = "id", value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub change_id: Option<ChangeId>,
    /// Print the brief file's bytes as they are, then a last line with the approval digest `briefs approve` would record (with --json: `body` and `digest` fields); what a human is shown before they answer
    #[arg(long)]
    pub body: bool,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `briefs check`.
#[derive(Debug, Args)]
pub struct BriefCheckArgs {
    /// The change to read (default: the repo's only live change)
    #[arg(id = "id", value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub change_id: Option<ChangeId>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `briefs attribute`.
#[derive(Debug, Args)]
pub struct BriefAttributeArgs {
    /// The change whose brief was written (default: the repo's only live change)
    #[arg(id = "id", value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub change_id: Option<ChangeId>,
    #[command(flatten)]
    pub author: crate::cli::AuthorArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `briefs approve`.
#[derive(Debug, Args)]
pub struct BriefApproveArgs {
    /// Who approved (the human, not the agent). Required unless --delegated
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: Option<String>,
    /// The human's own words. Required unless --delegated; with it, the approver's own words, required when the policy's entry takes the approver's own reading (`requires: approver-reading`) and refused otherwise
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    /// Record the human's answer on their behalf: the tool they were asked with (`ask`, `AskUserQuestion`, `chat`); an agent role may run the call only with it
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub relayed_via: Option<String>,
    /// With --relayed-via, where the human answered (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>` like `issue:123`, or an `https://` URL): required for relayed approvals, recorded in format-2 `approval-relay.json` beside the brief
    #[arg(long, value_name = "REF", value_parser = crate::relay::parse_relay_ref)]
    pub relay_ref: Option<String>,
    /// With --relayed-via or --delegated, the agent's actor id (default: the CANON_ACTOR environment variable)
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    /// The digest of the text read, as `<change>=<sha256:digest>`, in full or by its first eight or more hex digits (with or without `sha256:`) where it is a text shown here or committed, once per change; a brief whose digest differs is refused. With --relayed-via it is needed only for a text shown elsewhere: without it the text `canon briefs get <change> --body` showed this session stands, else the only text of the brief this work tree was shown. With --delegated it is needed only when the brief changed since the plan review the approval rests on (`review_holds: later-edits`): the refusal (EDITS_UNSHOWN) names the sections and the digest to pass; nothing is noted for it. A person who approves in their own name may give it, as a click on a page does: the approval is refused (BRIEF_PAGE_STALE) when the brief has changed since
    #[arg(long = "digest", value_name = "DIGEST")]
    pub digests: Vec<String>,
    /// Approve under a delegation (`delegation:` in `.canon/policy.yaml`, approved with the policy) instead of a human's answer: the declared role (--as or CANON_ROLE) must hold a `brief-approve` entry. Under `requires: clean-plan-review` the latest plan review of each brief (`canon reviews brief`) must be an `approve` by another actor with no open blocker finding, of the text as it is now or, with `review_holds: later-edits`, of an older one no edit added a risk to; under `requires: approver-reading` your own reading is enough, said with --note. Takes no --approver, --relayed-via or --relay-ref, and does not replace a person's own approval that holds; an unmet condition is DELEGATION_REQUIRED with the condition as its reason, and nothing is written
    #[arg(long)]
    pub delegated: bool,
    /// With --delegated, the approving session (default: the CANON_SESSION environment variable, else the harness's own: PI_SESSION_ID, CLAUDE_SESSION_ID, ANTIGRAVITY_CONVERSATION_ID, the first one set); one of them is required, and a value that differs from the harness's is refused. The approval is refused (SELF_APPROVAL) when this session or the actor wrote the brief
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    /// Optional idempotency key for the `policy assignment` preservation event of the policy approval the call records with the brief's: only when the policy was never approved (otherwise the policy approval on file is left as it is, and no event is written)
    #[arg(long, value_name = "KEY", value_parser = crate::cli::trimmed)]
    pub idempotency_key: Option<String>,
    /// The changes to approve, one answer for all, none written unless every one is approvable (default: the repo's only live change)
    #[arg(id = "changes", value_name = "CHANGE_ID", value_parser = crate::subject::parse_change_id)]
    pub change_ids: Vec<ChangeId>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
