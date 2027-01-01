//! `canon workflows` — the clap tree of the group (0.58).

use canon_model::ChangeId;
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum WorkflowCommand {
    /// Check every workflow definition and the scale file (workflow/1, scale/1): one line per problem with its file and JSON Pointer (exit 1), then each version's lock state (an unlocked or changed version exits 2); reads only
    Check(WorkflowCheckArgs),
    /// Lock every well-formed workflow and scale version not yet locked: append its digest to .canon/workflows.lock, never rewriting a line
    Lock(WorkflowLockArgs),
    /// Show one workflow version as written, or with --effective its steps after composition (extends)
    Get(WorkflowGetArgs),
    /// Show where a change stands in its workflows: its scale judgement, each step (done, skipped, not selected, pending, reopened) with the event that settled it, and its tagged records
    Status(WorkflowStatusArgs),
    /// Record a step of a change done (a workflow_event); refused when a step it requires is pending, or its evidence does not fit the step's kind
    Done(WorkflowDoneArgs),
    /// Record a skippable step of a change skipped, with the rationale (a workflow_event)
    Skip(WorkflowSkipArgs),
    /// Record the change's scale level with an answer to every criterion (a workflow_event); a level below the one the answers force is refused
    Judge(WorkflowJudgeArgs),
    /// Record the independent verification of a done step (a workflow_event): pass settles it, fail reopens it; refused from the session or actor that recorded it done
    Verify(WorkflowVerifyArgs),
    /// Record an authorized waiver for a `workflows.triggers` entry on a change (a workflow_event); refused when the trigger is unknown, has empty `waive_roles`, or `--workflow-role` is not permitted
    Waive(WorkflowWaiveArgs),
    /// Retire a workflow version the changes moved off, for a newer version of the same id: the bare run lists each change with the open steps it stops being asked for and a digest; --commit records one retire event per change, all or none. No record is deleted
    Retire(WorkflowRetireArgs),
    /// Close an open workflow version on changes whose governing subjects are already `shipped` or `adopted`: the bare run lists each change with the open steps it stops being asked for and a digest; --commit records one close event per change, all or none. No record is deleted
    Close(WorkflowCloseArgs),
    /// Withdraw the standing waivers of a `workflows.triggers` entry on a change (a workflow_event): no check counts a withdrawn waiver and its record is kept; writes nothing when none stands
    Unwaive(WorkflowUnwaiveArgs),
}

/// The flags of `workflows close`.
#[derive(Debug, Args)]
pub struct WorkflowCloseArgs {
    /// The changes whose governing subjects are already `shipped` or `adopted`, all closed or none
    #[arg(id = "changes", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_ids: Vec<ChangeId>,
    /// The workflow version to close, `<id>@<version>`
    #[arg(long, value_name = "NAME@VERSION")]
    pub workflow: String,
    /// Why the workflow is closed on these changes (one non-empty line); required with --commit
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub rationale: Option<String>,
    /// Also allow closing on changes whose governing subjects are not yet `shipped` or `adopted` (or have no adopting subject); `--commit` then requires a person (`--approver`) and refuses `--delegated`
    #[arg(long)]
    pub allow_unshipped: bool,
    #[command(flatten)]
    pub decision: crate::cli::DecisionArgs,
    #[command(flatten)]
    pub safety: crate::cli::SafetyArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows retire`.
#[derive(Debug, Args)]
pub struct WorkflowRetireArgs {
    /// The changes that moved off the version, all retired or none
    #[arg(id = "changes", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_ids: Vec<ChangeId>,
    /// The version to retire, `<id>@<version>`
    #[arg(long, value_name = "NAME@VERSION")]
    pub workflow: String,
    /// The higher version of the same workflow the changes follow instead, `<id>@<version>`; it must be locked
    #[arg(long, value_name = "NAME@VERSION")]
    pub successor: String,
    /// Why the changes follow the newer version (one non-empty line); required with --commit
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub rationale: Option<String>,
    #[command(flatten)]
    pub decision: crate::cli::DecisionArgs,
    #[command(flatten)]
    pub safety: crate::cli::SafetyArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows check`.
#[derive(Debug, Args)]
pub struct WorkflowCheckArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows lock`.
#[derive(Debug, Args)]
pub struct WorkflowLockArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows get`.
#[derive(Debug, Args)]
pub struct WorkflowGetArgs {
    /// The workflow version, `<id>@<version>`
    #[arg(id = "id", value_name = "ID")]
    pub workflow: String,
    /// Print the effective steps: the parent's steps with this version's entries applied
    #[arg(long)]
    pub effective: bool,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows status`.
#[derive(Debug, Args)]
pub struct WorkflowStatusArgs {
    /// The change
    #[arg(id = "change", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_id: ChangeId,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The writer of an event: `--actor` and `--session`.
#[derive(Debug, Args, Clone, Default)]
pub struct EventWriterArgs {
    /// The writer's actor id (default: the CANON_ACTOR environment variable); one word. A verification is refused to the actor that recorded the step done
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    /// The writer's session (default: the CANON_SESSION environment variable, else the harness's own: PI_SESSION_ID, CLAUDE_SESSION_ID, ANTIGRAVITY_CONVERSATION_ID, the first one set); one of them is required, and a value that differs from the harness's is refused. A verification is refused to the session that recorded the step done
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
}

/// The flags of `workflows done`.
#[derive(Debug, Args)]
pub struct WorkflowDoneArgs {
    /// The change
    #[arg(id = "change", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_id: ChangeId,
    /// The workflow version, `<id>@<version>`; it must be locked
    #[arg(long, value_name = "NAME@VERSION")]
    pub workflow: String,
    /// The step of the workflow
    #[arg(long, value_name = "STEP_ID")]
    pub step: String,
    /// The step's evidence, of its evidence kind: a relative path (path), a command line (command), a review id (review), a scenario, finding or workflow event id (record), a review or event id also as 8 or more digits of its short number, or a value of the pattern canon.yaml declares for the kind; required when the step's evidence is required
    #[arg(long, value_name = "TEXT")]
    pub evidence: Option<String>,
    /// The workflow role you act as (a name of the step's `role` list); required when the step names a role
    #[arg(long, value_name = "NAME")]
    pub workflow_role: Option<String>,
    /// The handing step's `done` event, for the first `done` of a step that receives a handoff (`handsTo`); its id, or 8 or more digits of its short number
    #[arg(long, value_name = "EVENT_ID")]
    pub from: Option<String>,
    /// Record this step retroactively after a downstream step or change evidence already exists (requires --rationale)
    #[arg(long)]
    pub retroactive: bool,
    /// Why this step is recorded retroactively (one non-empty line; required with --retroactive)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub rationale: Option<String>,
    #[command(flatten)]
    pub writer: EventWriterArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows skip`.
#[derive(Debug, Args)]
pub struct WorkflowSkipArgs {
    /// The change
    #[arg(id = "change", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_id: ChangeId,
    /// The workflow version, `<id>@<version>`; it must be locked
    #[arg(long, value_name = "NAME@VERSION")]
    pub workflow: String,
    /// The step to skip; it must be skippable unless the change's scale level does not select it
    #[arg(long, value_name = "STEP_ID")]
    pub step: String,
    /// Why the step is skipped (one non-empty line)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub rationale: String,
    #[command(flatten)]
    pub writer: EventWriterArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows judge`.
#[derive(Debug, Args)]
pub struct WorkflowJudgeArgs {
    /// The change
    #[arg(id = "change", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_id: ChangeId,
    /// The scale level judged (a level id of the scale file)
    #[arg(long, value_name = "LEVEL_ID")]
    pub level: String,
    /// One answer per criterion of the scale, `<criterion>=<value>`: yes or no, or a number (once per criterion)
    #[arg(long = "answer", value_name = "TEXT")]
    pub answers: Vec<String>,
    #[command(flatten)]
    pub writer: EventWriterArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows verify`.
#[derive(Debug, Args)]
pub struct WorkflowVerifyArgs {
    /// The change
    #[arg(id = "change", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_id: ChangeId,
    /// The workflow version, `<id>@<version>`; it must be locked
    #[arg(long, value_name = "NAME@VERSION")]
    pub workflow: String,
    /// The done step verified
    #[arg(long, value_name = "STEP_ID")]
    pub step: String,
    /// The verification's verdict: pass (the step counts as done) or fail (the step reopens)
    #[arg(long, value_parser = verdict_parser(), value_name = "STATE")]
    pub result: canon_model::VerifyVerdict,
    /// The workflow role you act as (a name of the step's `verify.role` list); required when the step names one
    #[arg(long, value_name = "NAME")]
    pub workflow_role: Option<String>,
    /// The verification's evidence, when the step's `verify.evidence` requires or accepts one (including `kind: artifact` repo-relative paths)
    #[arg(long, value_name = "TEXT")]
    pub evidence: Option<String>,
    #[command(flatten)]
    pub writer: EventWriterArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows waive`.
#[derive(Debug, Args)]
pub struct WorkflowWaiveArgs {
    /// The change
    #[arg(id = "change", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_id: ChangeId,
    /// The trigger id declared in canon.yaml `workflows.triggers`
    #[arg(long, value_name = "ID", value_parser = crate::cli::trimmed)]
    pub trigger: String,
    /// The workflow role authorizing the waiver (must appear in the trigger's `waive_roles`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub workflow_role: String,
    /// The reason the waiver stands on, one of the trigger's `waive_reasons`; required when the trigger declares any
    #[arg(long = "waive-reason", value_name = "ID", value_parser = crate::cli::trimmed)]
    pub waive_reason: Option<String>,
    /// Why the trigger is waived for this change (one non-empty line)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub rationale: String,
    /// External approval reference authorizing the waiver; required when the trigger sets `require_approval_ref: true`
    #[arg(long = "approval-ref", value_name = "REF", value_parser = crate::cli::trimmed)]
    pub approval_ref: Option<String>,
    /// Waive for one pull request: `gate check --diff` counts it only in the pull request that adds it, or the one named by `--pull-request`
    #[arg(long = "one-pr")]
    pub one_pr: bool,
    /// Pull request this `--one-pr` waiver applies to (`<owner>/<name>#<number>`, its URL, or a bare number); required with `--one-pr` in server mode
    #[arg(long = "pull-request", value_name = "PULL_REQUEST", value_parser = crate::links::parse_pull_request)]
    pub pull_request: Option<crate::links::PullRequestRef>,
    #[command(flatten)]
    pub writer: EventWriterArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `workflows unwaive`.
#[derive(Debug, Args)]
pub struct WorkflowUnwaiveArgs {
    /// The change
    #[arg(id = "change", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_id: ChangeId,
    /// The trigger whose waivers of the change are withdrawn: an id of canon.yaml `workflows.triggers`, or the one a waiver of the change names
    #[arg(long, value_name = "ID", value_parser = crate::cli::trimmed)]
    pub trigger: String,
    /// Why the waivers are withdrawn (one non-empty line)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub rationale: String,
    #[command(flatten)]
    pub writer: EventWriterArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// `--result`'s accepted values.
pub const VERDICT_VALUES: [&str; 2] = ["pass", "fail"];

/// A `--result` value no parser accepts.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a verdict: pass or fail")]
pub struct VerdictError(String);

fn parse_verdict(s: &str) -> Result<canon_model::VerifyVerdict, VerdictError> {
    match s {
        "pass" => Ok(canon_model::VerifyVerdict::Pass),
        "fail" => Ok(canon_model::VerifyVerdict::Fail),
        other => Err(VerdictError(other.to_string())),
    }
}

/// `--result` for clap, with the accepted values known to it.
pub fn verdict_parser() -> impl clap::builder::TypedValueParser<Value = canon_model::VerifyVerdict>
{
    crate::cli_error::closed_set(VERDICT_VALUES, parse_verdict)
}

/// `--workflow` and `--step` of a command that records a tag (0.58): the workflow version and step the record was made in.
#[derive(Debug, Args, Clone, Default)]
pub struct WorkflowTagArgs {
    /// The workflow version the record was made in, `<id>@<version>` (with --step); it must be locked. Required with --step, and on every record under canon.yaml `workflows.required: true`. A tag never settles a step: `canon workflows done` does
    #[arg(long, value_name = "NAME@VERSION")]
    pub workflow: Option<String>,
    /// The step of --workflow the record was made in; refused while a step it requires is pending in the change
    #[arg(long, value_name = "STEP_ID")]
    pub step: Option<String>,
}
