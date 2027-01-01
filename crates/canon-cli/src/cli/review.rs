//! `canon reviews` — the clap tree of the group.

use canon_model::{ChangeId, ProjectId, RoleId, ScenarioId, SubjectId};
use clap::{Args, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub enum ReviewCommand {
    /// Write one attributed Review record per scenario directly to the ledger, nothing to promote (exactly one provenance ref required). A review pins the scenario's digest and what its latest evidence says (verdict and checks); it counts only while both are unchanged. Each scenario must be indexed, or nothing is written (exit 2)
    Scenario(ReviewScenarioArgs),
    /// Write one attributed Review record for a chore or fix change directly to the ledger (exactly one provenance ref required). The review signs the change against the diff and pins its brief; an edit to the brief stales it. A chore or fix change needs this review (or fresh per-scenario reviews) before `subjects move --to shipped`
    Change(ReviewChangeArgs),
    /// Record an independent reviewer's verdict on a change's brief (a plan review), bound to the brief's digest as the reviewer read it (`canon briefs get --body`): `approve` or `revise`, in a round. Findings of the review are `canon findings create --review <review id>`. The plan review is what `canon briefs approve --delegated` reads under a policy `delegation:` entry; it is never a chore's sign-off. A digest that is not the brief's now is refused (exit 2) and nothing is written
    Brief(ReviewBriefArgs),
    /// Write one attributed surface Review record directly to the ledger covering a named product surface and one or more subjects (`--subjects`). Pins a meaning-based digest over covered scenarios and briefs plus optional `--code-scope` path globs (`surface-review-stale`); required before `subjects move --to adopted`
    Surface(ReviewSurfaceArgs),
}

/// The flags of `reviews scenario`.
#[derive(Debug, Args)]
pub struct ReviewScenarioArgs {
    /// The reviewed scenarios (`<area>.<surface>.<nn>`), one review each, all or nothing. Each must have a record (`canon inventory sync`), or nothing is written (exit 2)
    #[arg(id = "scenarios", value_name = "SCENARIO_ID", value_parser = crate::review::parse_scenario_id)]
    pub scenario_ids: Vec<ScenarioId>,
    #[command(flatten)]
    pub review: ReviewOptions,
}

/// The flags of `reviews change`.
#[derive(Debug, Args)]
pub struct ReviewChangeArgs {
    /// The chore or fix change to review
    #[arg(id = "change", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_id: ChangeId,
    #[command(flatten)]
    pub review: ReviewOptions,
}

/// The flags of `reviews brief`.
#[derive(Debug, Args)]
pub struct ReviewBriefArgs {
    /// The change whose brief was reviewed
    #[arg(id = "change", value_name = "CHANGE_ID", value_parser = crate::query::parse_change_id)]
    pub change_id: ChangeId,
    /// Spec corpus id of the change. Required only when canon.yaml configures more than one spec root
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// The reviewer's id (recorded as the review's author and as its reviewer). One line of text: the white space around it is trimmed; a control character or line break inside it is refused. A delegated approval is refused when its `--actor` is this id
    #[arg(long = "actor", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    /// The review's round, from 1: the first review of a brief is round 1, the review of the brief the planner revised after it is round 2
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub round: u32,
    /// approve (the brief has no blocker left in the reviewer's view) or revise (it needs changes; its blockers are findings)
    #[arg(long, value_parser = crate::review::plan_verdict_parser(), value_name = "VERDICT")]
    pub verdict: canon_model::PlanVerdict,
    /// The digest of the brief the reviewer read, as `<change>=<sha256:digest>`, in full or by its first eight or more hex digits (with or without `sha256:`) where it is a text shown here or committed; needed only for a text shown elsewhere. Without it the review binds to the text `canon briefs get <change> --body` showed the reviewing session. A review binds to this digest: it counts only while it is the brief's digest. One that is not the brief's now is refused
    #[arg(long = "digest", value_name = "DIGEST")]
    pub digest: Option<String>,
    /// The commit the reviewer had before them, as the review's pin: any git revision; the full sha is recorded. Outside git, or with no commit, the command refuses (COMMIT_REQUIRED)
    #[arg(long, value_name = "REV", default_value = crate::git_rev::DEFAULT_REV)]
    pub rev: String,
    /// The human's decision that lets a round past the policy's review round cap (`review-rounds`) be written: one line, the decision ticket `GT-<number>` (`gt-` is recorded as `GT-`), `MEM-<id>` or an `https://` URL. Stored with the actor as `plan.escalation`; refused when the round is within the cap or the policy sets no cap. A round lower than one already recorded is refused with or without it
    #[arg(long, value_name = "REF", value_parser = crate::round_cap::parse_escalation)]
    pub escalation: Option<String>,
    /// The reviewing session (recorded as actor.session_id), a separate process from the planner's: `--session`, else the CANON_SESSION environment variable, else the harness's own (PI_SESSION_ID, CLAUDE_SESSION_ID, ANTIGRAVITY_CONVERSATION_ID, the first one set). One of them is required, and a value that differs from the harness's is refused. A delegated approval is refused (SELF_REVIEW) when this session or the actor wrote the brief. A reviewer started as a child process inherits the parent's harness variable: clear it (`env -u PI_SESSION_ID`) and pass --session
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    /// The reviewer runtime's provider (e.g. anthropic, openai)
    #[arg(long, value_parser = crate::review::parse_runtime_label, value_name = "NAME")]
    pub reviewer_provider: Option<String>,
    /// The reviewer runtime's model id
    #[arg(long, value_parser = crate::review::parse_runtime_label, value_name = "NAME")]
    pub reviewer_model: Option<String>,
    /// The harness that ran the reviewer (e.g. omp, codex, claude)
    #[arg(long, value_parser = crate::review::parse_runtime_label, value_name = "NAME")]
    pub reviewer_harness: Option<String>,
    /// Number of candidate defects dropped after verification
    #[arg(long, value_name = "N")]
    pub dropped_count: Option<u32>,
    /// Explicitly attest a clean pass with zero remaining defects
    #[arg(long)]
    pub clean_pass: bool,
    #[command(flatten)]
    pub workflow_tag: crate::cli::workflow::WorkflowTagArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The options both review leaves share.
#[derive(Debug, Args)]
pub struct ReviewOptions {
    /// Spec corpus id of the scenarios. Required only when canon.yaml configures more than one spec root
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// The reviewer's id (recorded as the review's author and as its reviewer). One line of text: the white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long = "actor", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    /// Provenance ref (mutually exclusive with --original-spec-ref; exactly one required)
    #[arg(long, value_name = "TEXT")]
    pub upstream_ref: Option<String>,
    /// Provenance ref (mutually exclusive with --upstream-ref; exactly one required)
    #[arg(long, value_name = "TEXT")]
    pub original_spec_ref: Option<String>,
    /// The reviewer's role. Required unless the declared role (--as / CANON_ROLE) is implementer or reviewer, which it then defaults to
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    /// The reviewing session (recorded as actor.session_id): `--session`, else the CANON_SESSION environment variable, else the harness's own (PI_SESSION_ID, CLAUDE_SESSION_ID, ANTIGRAVITY_CONVERSATION_ID, the first one set). A value that differs from the harness's is refused; a signed review requires a session distinct from any target evidence or change-author session (REVIEW_DENIED)
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    /// How the reviewer's run ended: signed (an approval), indeterminate (ran, reached no verdict) or unavailable (could not run). Only signed counts; the others are recorded as review gaps
    #[arg(long, default_value = "signed", value_parser = crate::review::outcome_parser(), value_name = "REVIEW_OUTCOME")]
    pub review_outcome: canon_model::ReviewOutcome,
    /// The reviewer runtime's provider (e.g. anthropic, openai)
    #[arg(long, value_parser = crate::review::parse_runtime_label, value_name = "NAME")]
    pub reviewer_provider: Option<String>,
    /// The reviewer runtime's model id
    #[arg(long, value_parser = crate::review::parse_runtime_label, value_name = "NAME")]
    pub reviewer_model: Option<String>,
    /// The harness that ran the reviewer (e.g. omp, codex, claude)
    #[arg(long, value_parser = crate::review::parse_runtime_label, value_name = "NAME")]
    pub reviewer_harness: Option<String>,
    /// A file the reviewer looked at (screenshot, recording); repeatable; must be inside the repo. Stored in .canon/artifacts/sha256/ and re-hashed by `canon gate check`
    #[arg(long = "artifact", value_name = "PATH")]
    pub artifacts: Vec<PathBuf>,
    /// Per-file size limit for the artifact store (.canon/artifacts/sha256/), in MiB; a larger file is refused
    #[arg(long, value_name = "N", default_value_t = canon_gate::DEFAULT_MAX_ARTIFACT_MIB, value_parser = crate::cli::safe_min1)]
    pub max_artifact_mib: u64,
    /// Number of candidate defects dropped after verification
    #[arg(long, value_name = "N")]
    pub dropped_count: Option<u32>,
    /// Explicitly attest a clean pass with zero remaining defects
    #[arg(long)]
    pub clean_pass: bool,
    #[command(flatten)]
    pub workflow_tag: crate::cli::workflow::WorkflowTagArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// The flags of `reviews surface`.
#[derive(Debug, Args)]
pub struct ReviewSurfaceArgs {
    /// Surface identifier (kebab-case slug, e.g. `onboarding`, `checkout-sheet`)
    #[arg(id = "surface", value_name = "NAME", value_parser = crate::review::parse_surface_slug)]
    pub surface: String,
    /// Covered subject ids (repeatable); every subject must exist in the ledger
    #[arg(long = "subjects", required = true, value_parser = crate::subject::parse_subject_id, value_name = "SUBJECT_ID")]
    pub subjects: Vec<SubjectId>,
    /// Overall verdict for the surface: `pass` or `reject`
    #[arg(long, value_parser = crate::review::surface_verdict_parser(), value_name = "VERDICT")]
    pub verdict: canon_model::SurfaceVerdict,
    /// How completely the surface was shown during review: `shown`, `partly`, or `not-shown` (`pass` cannot be paired with `not-shown`)
    #[arg(long, value_parser = crate::review::surface_fidelity_parser(), value_name = "FIDELITY")]
    pub fidelity: canon_model::SurfaceFidelity,
    /// Per-subject verdict override (`<subject-id>=<pass|reject>`); repeatable; subject must be listed in `--subjects`
    #[arg(long = "except", value_name = "TEXT")]
    pub exceptions: Vec<String>,
    /// Path globs scoped to this surface (repeatable); modifications matching any glob trigger `surface-review-stale`
    #[arg(long = "code-scope", value_name = "TEXT")]
    pub code_scopes: Vec<String>,
    /// Reviewer note (one line; required when `--verdict reject` or `--fidelity` is not `shown`)
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    /// Spec corpus id. Required only when canon.yaml configures more than one spec root
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// The reviewer's id (recorded as the review's author and as its reviewer). One line of text: the white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long = "actor", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    /// The commit the reviewer observed, recorded as the review's pin: any git revision; the full sha is recorded
    #[arg(long, value_name = "REV", default_value = crate::git_rev::DEFAULT_REV)]
    pub rev: String,
    /// The reviewing session (recorded as actor.session_id): `--session`, else CANON_SESSION, else the harness's own
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    /// The reviewer runtime's provider (e.g. anthropic, openai)
    #[arg(long, value_parser = crate::review::parse_runtime_label, value_name = "NAME")]
    pub reviewer_provider: Option<String>,
    /// The reviewer runtime's model id
    #[arg(long, value_parser = crate::review::parse_runtime_label, value_name = "NAME")]
    pub reviewer_model: Option<String>,
    /// The harness that ran the reviewer (e.g. omp, codex, claude)
    #[arg(long, value_parser = crate::review::parse_runtime_label, value_name = "NAME")]
    pub reviewer_harness: Option<String>,
    /// Number of candidate defects dropped after verification
    #[arg(long, value_name = "N")]
    pub dropped_count: Option<u32>,
    /// Explicitly attest a clean pass with zero remaining defects
    #[arg(long)]
    pub clean_pass: bool,
    #[command(flatten)]
    pub workflow_tag: crate::cli::workflow::WorkflowTagArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
