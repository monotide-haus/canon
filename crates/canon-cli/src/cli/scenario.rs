//! `canon scenarios` — the clap tree of the group.

use canon_model::{ChangeId, ProjectId, ProofLevel, ScenarioId, SubjectId};
use clap::{Args, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub enum ScenarioCommand {
    /// Append a tagged scenario stub to its .feature file (created if missing); many at once with `--input`
    #[command(name = "create")]
    New(ScenarioNewArgs),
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
    /// Optional proof tag: where the scenario must be proven (`package`, `stack` or `live`, ordered `package < stack < live`; a scenario with no tag is `package`). Writes `@proof:<level>`; under `spec_coverage.require_proof` a `@proof:live` scenario closes only on evidence recorded with `canon evidence add --proof live`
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
