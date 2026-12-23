//! `canon divergences` — the clap tree of the group.

use super::PromoteArgs;
use canon_model::{ProjectId, RoleId, ScenarioId};
use chrono::{DateTime, Utc};
use clap::{Args, Subcommand};

/// The flags of `divergences add`.
#[derive(Debug, clap::Args)]
pub struct DivergenceAddArgs {
    /// The scenario (`<area>.<surface>.<nn>`)
    #[arg(id = "scenario", value_name = "SCENARIO_ID", value_parser = crate::review::parse_scenario_id)]
    pub scenario_id: ScenarioId,
    /// Spec corpus id of the scenario. Required only when canon.yaml configures more than one spec root
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    /// The divergence state to record (deferred needs --reason and --expiry)
    #[arg(long, value_name = "STATE", default_value = "open", value_parser = clap::builder::PossibleValuesParser::new(["open", "still-divergent", "resolved", "deferred"]))]
    pub state: String,
    /// Why the divergence is recorded; required with `--state deferred`
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
    /// When a deferral lapses: an RFC 3339 date (`2030-01-01`, UTC midnight) or date-time (`2030-01-01T10:00:00Z`); required with `--state deferred`
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub expiry: Option<DateTime<Utc>>,
    /// The review round this version belongs to (1-based)
    #[arg(long, default_value_t = 1, value_name = "N")]
    pub round: u32,
    /// The reviewer recording this (recorded as the divergence's reviewer and actor)
    #[arg(long = "actor", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    #[command(flatten)]
    pub session: crate::cli::SessionArgs,
    /// Free-text detail recorded on the version (optional)
    #[arg(long, value_name = "TEXT")]
    pub detail: Option<String>,
    /// The role this record is attributed to (default: the role declared with --as / CANON_ROLE)
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    #[command(flatten)]
    pub promote: PromoteArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum DivergenceCliCommand {
    /// Add a divergence candidate, staged with no run_seq yet (commit it with `canon gate promote --kind divergence`, or in the same run with --promote / `write: { promote: auto }`)
    Add(DivergenceAddArgs),
    /// Directly record a resolved divergence
    Resolve(DivergenceResolveArgs),
    /// Directly record a deferred divergence (requires --reason/--expiry)
    Defer(DivergenceDeferArgs),
    /// Accept a divergent scenario as a tracked known gap (a reviewer step): its latest evidence must be divergent and not the accepting actor's or session's. The acceptance pins that evidence, so new evidence ends it, and lapses at --expiry; until then the ship guard counts the cell as covered while `status` and `gate check` list it as `accepted-divergence`
    Accept(DivergenceAcceptArgs),
    /// List the current divergence burn-down state
    List(DivergenceListArgs),
}

#[derive(Debug, Args)]
pub struct DivergenceResolveArgs {
    /// The scenario (`<area>.<surface>.<nn>`)
    #[arg(id = "scenario", value_name = "SCENARIO_ID", value_parser = crate::review::parse_scenario_id)]
    pub scenario_id: ScenarioId,
    /// Spec corpus id of the scenario. Required only when canon.yaml configures more than one spec root
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    /// The review round this version belongs to (1-based)
    #[arg(long, default_value_t = 1, value_name = "N")]
    pub round: u32,
    /// The reviewer recording this (recorded as the divergence's reviewer and actor)
    #[arg(long = "actor", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    #[command(flatten)]
    pub session: crate::cli::SessionArgs,
    /// Free-text detail recorded on the version (optional)
    #[arg(long, value_name = "TEXT")]
    pub detail: Option<String>,
    /// The role this record is attributed to (default: the role declared with --as / CANON_ROLE)
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct DivergenceDeferArgs {
    /// The scenario (`<area>.<surface>.<nn>`)
    #[arg(id = "scenario", value_name = "SCENARIO_ID", value_parser = crate::review::parse_scenario_id)]
    pub scenario_id: ScenarioId,
    /// Spec corpus id of the scenario. Required only when canon.yaml configures more than one spec root
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    /// The review round this version belongs to (1-based)
    #[arg(long, default_value_t = 1, value_name = "N")]
    pub round: u32,
    /// The reviewer recording this (recorded as the divergence's reviewer and actor)
    #[arg(long = "actor", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    #[command(flatten)]
    pub session: crate::cli::SessionArgs,
    /// Why the divergence is deferred
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    /// When the deferral lapses: an RFC 3339 date (`2030-01-01`, UTC midnight) or date-time (`2030-01-01T10:00:00Z`)
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub expiry: DateTime<Utc>,
    /// The role this record is attributed to (default: the role declared with --as / CANON_ROLE)
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct DivergenceAcceptArgs {
    /// The accepted scenarios (`<area>.<surface>.<nn>`), one acceptance each, all or nothing
    #[arg(id = "scenarios", value_name = "SCENARIO_ID", value_parser = crate::review::parse_scenario_id)]
    pub scenario_ids: Vec<ScenarioId>,
    /// Spec corpus id of the scenarios. Required only when canon.yaml configures more than one spec root
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// Why the gap is accepted
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    /// Where the gap is tracked: an issue URL or reference
    #[arg(long, value_name = "TEXT")]
    pub tracking: String,
    /// When the acceptance stops holding: an RFC 3339 date (`2030-01-01`, UTC midnight) or date-time (`2030-01-01T10:00:00Z`); none means it holds until new evidence
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub expiry: Option<DateTime<Utc>>,
    /// The reviewer recording this (recorded as the divergence's reviewer and actor)
    #[arg(long = "actor", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    /// Must be reviewer (default: the declared role, --as / CANON_ROLE; required when none is declared)
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    /// The accepting session (recorded as actor.session_id); it must not be one that attested the scenario's evidence
    #[arg(long = "session", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    /// Which divergent judgment kind to accept (`verification` or `validation`); inferred when only one kind is divergent
    #[arg(long, value_parser = crate::divergence::judgment_parser(), value_name = "KIND")]
    pub judgment: Option<canon_model::EvidenceJudgmentKind>,
    /// Which evidence role's divergent judgment to accept; inferred when only one role is divergent
    #[arg(long = "evidence-role", value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub evidence_role: Option<RoleId>,
    /// Record the human's answer on their behalf: the tool they were asked with (`ask`, `AskUserQuestion`, `chat`); an agent role may run the call only with it, and then --approver and --note are required
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub relayed_via: Option<String>,
    /// With --relayed-via, where the human answered (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>` like `issue:123`, or an `https://` URL): required for relayed decisions
    #[arg(long, value_name = "REF", value_parser = crate::relay::parse_relay_ref)]
    pub relay_ref: Option<String>,
    /// With --relayed-via, who the human is
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: Option<String>,
    /// With --relayed-via, the human's answer as they gave it
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct DivergenceListArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    /// Governs Deferred expiry; an RFC 3339 date (`2030-01-01`, UTC midnight) or date-time (`2030-01-01T10:00:00Z`); defaults to now
    #[arg(long, value_parser = canon_model::timestamp::shape_only, value_name = "TIMESTAMP")]
    pub as_of: Option<DateTime<Utc>>,
    #[arg(from_global)]
    pub json: bool,
    #[command(flatten)]
    pub page: crate::paging::PageFlags,
    /// With --json, keep only these members of each scenario (comma-separated field paths: state, reason, expiry, tracking; projectId and scenarioId are always kept)
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
}
