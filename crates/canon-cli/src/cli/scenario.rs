//! `canon scenarios` — the clap tree of the group.

use canon_model::{ChangeId, ProjectId, ProofLevel, ScenarioId, SubjectId};
use clap::{Args, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub enum ScenarioCommand {
    /// Append a tagged scenario stub to its .feature file (created if missing); many at once with `--input`
    #[command(name = "create")]
    New(ScenarioNewArgs),
    /// Retire a scenario whose behavior was intentionally removed (a human's decision; keeps ledger history and drops from dangling)
    Retire(ScenarioRetireArgs),
    /// Supersede a scenario with one or more active replacement scenario ids (a human's decision; records queryable lineage)
    Supersede(ScenarioSupersedeArgs),
    /// Append a provenance/approver amendment to an existing retired or superseded scenario_state record without deleting the original
    Amend(ScenarioAmendArgs),
}

/// Arguments for `canon scenarios amend`.
#[derive(Debug, Args)]
pub struct ScenarioAmendArgs {
    /// The closed scenario id whose approver provenance is amended (<area>.<surface>.<nn>)
    #[arg(id = "id", value_name = "ID", value_parser = crate::review::parse_scenario_id)]
    pub scenario_id: ScenarioId,
    /// Why the approver provenance is amended (one line)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    /// Additional decision reference to attach to the amendment (repeatable)
    #[arg(long = "ref", value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub refs: Vec<String>,
    /// The corrected human approver name
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: String,
    /// Spec corpus root id; required only when canon.yaml configures more than one spec root and the scenario cannot be inferred uniquely
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// Record the human's answer on their behalf: the tool they were asked with (`ask`, `AskUserQuestion`, `chat`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub relayed_via: Option<String>,
    /// With --relayed-via, where the human answered (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>`, or an `https://` URL)
    #[arg(long, value_name = "REF", value_parser = crate::relay::parse_relay_ref)]
    pub relay_ref: Option<String>,
    /// With --relayed-via, the agent's actor id (default: CANON_ACTOR)
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    #[command(flatten)]
    pub session: crate::cli::SessionArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// Arguments for `canon scenarios retire`.
#[derive(Debug, Args)]
pub struct ScenarioRetireArgs {
    /// The scenario id to retire (<area>.<surface>.<nn>)
    #[arg(id = "id", value_name = "ID", value_parser = crate::review::parse_scenario_id)]
    pub scenario_id: ScenarioId,
    /// Why, in the human's words (one line)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    /// Decision reference (ADR, PR, issue URL, commit; repeatable)
    #[arg(long = "ref", value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub refs: Vec<String>,
    /// Who decided (the human, not the agent)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: String,
    /// Spec corpus root id; required only when canon.yaml configures more than one spec root and the scenario cannot be inferred uniquely
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// Record the human's answer on their behalf: the tool they were asked with (`ask`, `AskUserQuestion`, `chat`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub relayed_via: Option<String>,
    /// With --relayed-via, where the human answered (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>`, or an `https://` URL)
    #[arg(long, value_name = "REF", value_parser = crate::relay::parse_relay_ref)]
    pub relay_ref: Option<String>,
    /// With --relayed-via, the agent's actor id (default: CANON_ACTOR)
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    #[command(flatten)]
    pub session: crate::cli::SessionArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

/// Arguments for `canon scenarios supersede`.
#[derive(Debug, Args)]
pub struct ScenarioSupersedeArgs {
    /// The scenario id to supersede (<area>.<surface>.<nn>)
    #[arg(id = "id", value_name = "ID", value_parser = crate::review::parse_scenario_id)]
    pub scenario_id: ScenarioId,
    /// Active replacement scenario id(s) (repeatable; at least one required)
    #[arg(long = "by", value_name = "SCENARIO_ID", value_parser = crate::review::parse_scenario_id)]
    pub by: Vec<ScenarioId>,
    /// Why, in the human's words (one line)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    /// Decision reference (ADR, PR, issue URL, commit; repeatable)
    #[arg(long = "ref", value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub refs: Vec<String>,
    /// Who decided (the human, not the agent)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: String,
    /// Spec corpus root id; required only when canon.yaml configures more than one spec root and the scenario cannot be inferred uniquely
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    /// Record the human's answer on their behalf: the tool they were asked with (`ask`, `AskUserQuestion`, `chat`)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub relayed_via: Option<String>,
    /// With --relayed-via, where the human answered (`GT-<number>` for a decision ticket, `session:<id>#<turn>`, `<scheme>:<id>`, or an `https://` URL)
    #[arg(long, value_name = "REF", value_parser = crate::relay::parse_relay_ref)]
    pub relay_ref: Option<String>,
    /// With --relayed-via, the agent's actor id (default: CANON_ACTOR)
    #[arg(long, env = "CANON_ACTOR", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor: Option<String>,
    #[command(flatten)]
    pub session: crate::cli::SessionArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ScenarioNewArgs {
    /// <area>.<surface>.<nn> scenario tag
    #[arg(long = "id", id = "id", value_name = "ID", value_parser = crate::scaffold::parse_scenario_tag)]
    pub tag: ScenarioId,
    /// The Scenario: header label
    #[arg(long, value_name = "TEXT")]
    pub title: String,
    /// Optional subject id tag to pin above the scenario
    #[arg(long = "subject", value_parser = crate::subject::parse_subject_id, value_name = "SUBJECT_ID")]
    pub subject_id: Option<SubjectId>,
    /// Optional lane tag to classify the scenario
    #[arg(long, value_parser = crate::scaffold::parse_lane_slug, value_name = "NAME")]
    pub lane: Option<String>,
    /// Optional case tag: which path of the behavior this scenario
    /// specifies (`happy`, `failure`, `edge` in the base vocabulary)
    #[arg(long, value_parser = crate::scaffold::parse_lane_slug, value_name = "NAME")]
    pub case: Option<String>,
    /// Optional proof tag: where the scenario must be proven (`package`, `stack` or `live`, ordered `package < stack < live`; a scenario with no tag is `package`). Writes `@proof:<level>`; under the lint rule `proof-level` a `@proof:live` scenario closes only on evidence recorded with `canon evidence add --proof live`
    #[arg(long, value_parser = crate::cli_error::closed_set(["package", "stack", "live"], |word| ProofLevel::parse(word).ok_or("expected one of: package, stack, live")), value_name = "LEVEL")]
    pub proof: Option<ProofLevel>,
    /// The brief flow step this scenario covers (`F1`): writes `@flow:<change>.<F-id>`.
    /// The change is --change, else the newest change of --subject, else the only live change
    #[arg(long, value_name = "FLOW_ID")]
    pub flow: Option<String>,
    /// The change whose brief defines --flow (default: --subject's newest adopted change)
    #[arg(long = "change", value_parser = crate::subject::parse_change_id, value_name = "CHANGE_ID")]
    pub change_id: Option<ChangeId>,
    /// Agent id written into provenance (env: CANON_ACTOR)
    #[arg(long = "actor", env = "CANON_ACTOR", default_value = "canon-scaffold", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    #[command(flatten)]
    pub session: crate::cli::SessionArgs,
    /// Target .feature file (default: derived from <tag>; must live under a specs.roots[] entry)
    #[arg(long, value_name = "FILE")]
    pub feature: Option<PathBuf>,
    /// Which configured `specs.roots[]` entry to write under, by its id. Required only when the repo configures more than one
    #[arg(long = "project", value_parser = crate::review::parse_project_id, value_name = "PROJECT_ID")]
    pub project_id: Option<ProjectId>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
