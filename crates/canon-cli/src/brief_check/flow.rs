//! Flow coverage: which scenarios are tagged with each flow step of a change, read from the spec roots' `.feature` files.

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::{GateContext, GateCtx};
use canon_model::{ChangeId, paths};
use serde::Serialize;

use crate::brief_check::load::resolve_change;
use crate::brief_check::structure::{Out, flow_and_detail, sections};
use crate::cli_error::CliError;

// ───────────────────────────── flow coverage ─────────────────────────────

/// One scenario a flow step points at.
#[derive(Debug, Clone)]
pub struct FlowScenario {
    /// The scenario's `<area>.<surface>.<nn>` id.
    pub id: String,
    pub title: String,
    /// Whether it is tagged `@case:failure`.
    pub failure: bool,
}

/// Flow step id (`F1`) → the scenarios tagged `@flow:<change>.<F-id>`.
pub type FlowIndex = BTreeMap<String, Vec<FlowScenario>>;

/// Why a flow lookup could not answer.
#[derive(Debug, thiserror::Error)]
pub enum FlowError {
    /// `canon.yaml`'s spec roots cannot be read.
    #[error(transparent)]
    SpecRoots(#[from] crate::inventory::InventoryError),
    /// No operand named the change and the repo's only live change could not be picked.
    #[error("{} — {}; name the change as the operand", .0.code(), .0.message())]
    ChangeUnresolved(#[source] CliError),
    /// The change has no `brief.md` to read flow steps from.
    #[error(
        "change `{change}` has no brief at {}/{change}/brief.md; write it with `canon changes create`",
        paths::CHANGES_DIR
    )]
    NoBrief { change: String },
    /// The brief is in the old format: its flow steps are not read.
    #[error("{}", crate::old_briefs::message(&[(change.as_str(), what.as_str())]))]
    OldFormat { change: String, what: String },
    /// The brief defines no flow step at all.
    #[error(
        "the brief of change `{change}` defines no flow steps (`F1`, `F2`, …); write the flow first"
    )]
    NoFlowSteps { change: String },
    /// The brief defines steps, but not the one asked for.
    #[error("the brief of change `{change}` defines no flow step `{flow}` (it has {known})")]
    UnknownFlowStep {
        change: String,
        flow: String,
        known: String,
    },
    /// The ledger cannot be read into a gate context.
    #[error(transparent)]
    Ledger(#[from] canon_gate::GateContextError),
    /// A spec root directory of canon.yaml cannot be read (`SPEC_ROOT_DENIED`, `SPEC_ROOT_INVALID`, `SPEC_ROOT_UNAVAILABLE`).
    #[error("spec root `{root}` cannot be read: {source}")]
    SpecRootDir {
        root: String,
        #[source]
        source: std::io::Error,
    },
    /// No subject carries the id.
    #[error("no subject `{0}`")]
    NoSubject(String),
    /// The subject has adopted no change.
    #[error(
        "subject `{0}` has not adopted a change; run `canon changes create --id <slug> --subject {0}`"
    )]
    NoAdoptedChange(String),
}

/// The scenarios pointing at `change`'s flow steps (module doc, "Flow
/// coverage"): the one function the `@flow:` tag lookup lives in. It
/// reads the `.feature` files under the spec roots through the same
/// Gherkin scan `canon inventory sync` indexes them with (one scan per
/// file per process, [`crate::inventory::feature_file_scan`]), so the
/// gate, status and the brief rules cannot disagree, and a tag written a
/// moment ago counts without a sync.
pub fn flow_scenarios(repo: &Path, change: &ChangeId) -> Result<FlowIndex, FlowError> {
    flow_scenarios_among(repo, &crate::scenario_state::local_states(repo), change)
}

/// [`flow_scenarios`] for a caller that holds the ledger's `scenario_state` records.
pub(crate) fn flow_scenarios_among(
    repo: &Path,
    states: &[canon_model::ScenarioState],
    change: &ChangeId,
) -> Result<FlowIndex, FlowError> {
    Ok(flow_indexes(repo, states)?
        .remove(change.as_str())
        .unwrap_or_default())
}

/// [`flow_scenarios`] for a command that asks about several changes: the `.feature` files are walked when the first one
/// is asked for, and once.
#[derive(Debug)]
pub struct FlowScenarios<'a> {
    repo: &'a Path,
    states: &'a [canon_model::ScenarioState],
    by_change: std::cell::OnceCell<Result<BTreeMap<String, FlowIndex>, FlowError>>,
}

impl<'a> FlowScenarios<'a> {
    /// `states` are the ledger's `scenario_state` records: a retired or superseded scenario covers no step.
    pub fn lazy(repo: &'a Path, states: &'a [canon_model::ScenarioState]) -> Self {
        Self {
            repo,
            states,
            by_change: std::cell::OnceCell::new(),
        }
    }

    /// [`Self::lazy`] over an index the caller has already made, from scans it took itself ([`flow_indexes_over`]).
    pub(crate) fn made(
        repo: &'a Path,
        states: &'a [canon_model::ScenarioState],
        by_change: Result<BTreeMap<String, FlowIndex>, FlowError>,
    ) -> Self {
        Self {
            repo,
            states,
            by_change: std::cell::OnceCell::from(by_change),
        }
    }

    /// The scenarios pointing at `change`'s flow steps; empty when none does.
    pub fn of(&self, change: &ChangeId) -> Result<&FlowIndex, &FlowError> {
        static NONE: FlowIndex = FlowIndex::new();
        self.by_change
            .get_or_init(|| flow_indexes(self.repo, self.states))
            .as_ref()
            .map(|by_change| by_change.get(change.as_str()).unwrap_or(&NONE))
    }
}

/// The [`FlowIndex`] of every change a `@flow:<change>.<F-id>` tag names, by change id.
fn flow_indexes(
    repo: &Path,
    states: &[canon_model::ScenarioState],
) -> Result<BTreeMap<String, FlowIndex>, FlowError> {
    flow_indexes_over(repo, states, |path, each| {
        let Some(file) = crate::inventory::feature_file_scan(path) else {
            return;
        };
        for scenario in &file.scan.scenarios {
            each(
                &scenario.scenario_id,
                &scenario.title,
                scenario.case_tags.iter().any(|c| c == "failure"),
                &scenario.flow_tags,
            );
        }
    })
}

/// A scenario of a `.feature` file that points at a flow step: all the flow rules take of the file.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub(crate) struct TaggedScenario {
    pub id: String,
    pub title: String,
    pub failure: bool,
    /// The `@flow:` tags, `<change>.<F-id>`.
    pub flows: Vec<String>,
}

impl TaggedScenario {
    /// The tagged scenarios of the file at `path`, none when it is not text; `None` when it cannot be read.
    pub(crate) fn of_file(path: &Path) -> Option<Vec<TaggedScenario>> {
        let Some(file) = crate::inventory::feature_file_scan(path) else {
            return std::fs::read(path).ok().map(|_| Vec::new());
        };
        Some(
            file.scan
                .scenarios
                .iter()
                .filter(|scenario| !scenario.flow_tags.is_empty())
                .map(|scenario| TaggedScenario {
                    id: scenario.scenario_id.clone(),
                    title: scenario.title.clone(),
                    failure: scenario.case_tags.iter().any(|c| c == "failure"),
                    flows: scenario.flow_tags.clone(),
                })
                .collect(),
        )
    }
}

/// What [`flow_indexes_over`] is told of one scenario: its id, title, whether it is a failure case, and its `@flow:` tags.
pub(crate) type EachScenario<'a> = dyn FnMut(&str, &str, bool, &[String]) + 'a;

/// The [`FlowIndex`] of every change, from the scenarios `scan` gives of each `.feature` file of the spec roots.
pub(crate) fn flow_indexes_over(
    repo: &Path,
    states: &[canon_model::ScenarioState],
    mut scan: impl FnMut(&Path, &mut EachScenario<'_>),
) -> Result<BTreeMap<String, FlowIndex>, FlowError> {
    let roots = crate::inventory::load_spec_roots(&repo.join("canon.yaml"))?;
    let closed = crate::scenario_state::closed_scenario_keys(states);
    let mut by_change: BTreeMap<String, FlowIndex> = BTreeMap::new();
    for root in roots {
        // A root the system refuses, that is no directory, or that fails in a way a repeat can pass is refused; a root that is not there holds no scenarios.
        match canon_store::eio::read_dir(&root.root) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(FlowError::SpecRootDir {
                    root: root.id.as_str().to_string(),
                    source,
                });
            }
        }
        for path in canon_fmt::util::feature_files(&root.root) {
            scan(&path, &mut |id, title, failure, flows| {
                if closed.contains(&(root.id.as_str(), id)) {
                    return;
                }
                // A change id holds no dot, so the first one ends it.
                for (change, step) in flows.iter().filter_map(|tag| tag.split_once('.')) {
                    let steps = by_change
                        .entry(change.to_string())
                        .or_default()
                        .entry(step.to_string())
                        .or_default();
                    if !steps.iter().any(|s| s.id == id) {
                        steps.push(FlowScenario {
                            id: id.to_string(),
                            title: title.to_string(),
                            failure,
                        });
                    }
                }
            });
        }
    }
    Ok(by_change)
}

/// The changes the `@flow:<change>.<F-id>` tags of every scenario name
/// (0.25 D1), keyed by spec root and scenario id, in tag order, read
/// through the same Gherkin scan as [`flow_scenarios`]. Each spec root is
/// walked on its first lookup, and once: a command that never asks pays no
/// walk, one that asks about one scenario walks only that scenario's root,
/// and one that asks per scenario walks each root once.
#[derive(Debug)]
pub struct FlowChangesIndex(std::cell::OnceCell<Vec<RootFlows>>);

/// The spec roots of one project id of a [`FlowChangesIndex`] (in
/// configuration order) and, once read, their scenarios' flow changes by
/// scenario id.
#[derive(Debug)]
struct RootFlows {
    id: String,
    roots: Vec<std::path::PathBuf>,
    flows: std::cell::OnceCell<BTreeMap<String, Vec<ChangeId>>>,
}

impl FlowChangesIndex {
    /// An index that reads the spec configuration and walks a root on first
    /// lookup.
    pub fn lazy() -> Self {
        Self(std::cell::OnceCell::new())
    }

    /// The changes the `@flow:` tags of scenario `scenario_id` in spec
    /// root `project` name, in tag order. Empty for an untagged scenario,
    /// an unknown root or an unreadable spec configuration.
    pub fn changes_of(
        &self,
        repo: &Path,
        project: &canon_model::ProjectId,
        scenario_id: &canon_model::ScenarioId,
    ) -> &[ChangeId] {
        let roots = self.0.get_or_init(|| {
            let mut grouped: Vec<RootFlows> = Vec::new();
            for root in
                crate::inventory::load_spec_roots(&repo.join("canon.yaml")).unwrap_or_default()
            {
                match grouped
                    .iter_mut()
                    .find(|group| group.id == root.id.as_str())
                {
                    Some(group) => group.roots.push(root.root),
                    None => grouped.push(RootFlows {
                        id: root.id.as_str().to_string(),
                        roots: vec![root.root],
                        flows: std::cell::OnceCell::new(),
                    }),
                }
            }
            grouped
        });
        let Some(group) = roots.iter().find(|group| group.id == project.as_str()) else {
            return &[];
        };
        group
            .flows
            .get_or_init(|| Self::walk(&group.roots))
            .get(scenario_id.as_str())
            .map_or(&[], Vec::as_slice)
    }

    fn walk(roots: &[std::path::PathBuf]) -> BTreeMap<String, Vec<ChangeId>> {
        let mut flows: BTreeMap<String, Vec<ChangeId>> = BTreeMap::new();
        for path in roots
            .iter()
            .flat_map(|root| canon_fmt::util::feature_files(root))
        {
            let Some(file) = crate::inventory::feature_file_scan(&path) else {
                continue;
            };
            for scenario in &file.scan.scenarios {
                for tag in &scenario.flow_tags {
                    let Some(change) = tag
                        .rsplit_once('.')
                        .and_then(|(change, _)| ChangeId::parse(change).ok())
                    else {
                        continue;
                    };
                    let changes = flows.entry(scenario.scenario_id.clone()).or_default();
                    if !changes.contains(&change) {
                        changes.push(change);
                    }
                }
            }
        }
        flows
    }
}

/// The flow step ids `change`'s brief defines, in order; empty for a
/// legacy brief or no brief.
pub fn flow_ids(repo: &Path, change: &ChangeId) -> Vec<String> {
    let Some(path) = crate::brief::canon_brief(repo, change) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let brief = canon_ingest::brief::parse(&text);
    let secs = sections(&brief);
    let mut sink = Out {
        findings: Vec::new(),
    };
    flow_and_detail(&mut sink, &secs)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

/// The `<change>.<F-id>` value of the `@flow:` tag `canon scenarios create
/// --flow <flow>` writes. The change is `change` when given, else the
/// newest change `subject` adopted, else the repo's only live change.
/// Refuses a flow id the change's brief does not define.
pub fn flow_tag_value(
    repo: &Path,
    subject: Option<&canon_model::SubjectId>,
    change: Option<&ChangeId>,
    flow: &str,
) -> Result<String, FlowError> {
    let change = match (change, subject) {
        (Some(change), _) => change.clone(),
        (None, Some(subject)) => newest_change_of(repo, subject)?,
        (None, None) => resolve_change(repo, None)
            .map(|(change, _)| change)
            .map_err(FlowError::ChangeUnresolved)?,
    };
    let Some(path) = crate::brief::canon_brief(repo, &change) else {
        return Err(FlowError::NoBrief {
            change: change.as_str().to_string(),
        });
    };
    if let Some(old) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| canon_ingest::brief::parse(&text).old_format)
    {
        return Err(FlowError::OldFormat {
            change: change.as_str().to_string(),
            what: old.describe(),
        });
    }
    let ids = flow_ids(repo, &change);
    if ids.iter().any(|id| id == flow) {
        return Ok(format!("{}.{flow}", change.as_str()));
    }
    Err(if ids.is_empty() {
        FlowError::NoFlowSteps {
            change: change.as_str().to_string(),
        }
    } else {
        FlowError::UnknownFlowStep {
            change: change.as_str().to_string(),
            flow: flow.to_string(),
            known: ids.join(", "),
        }
    })
}

/// The newest change `subject` adopted ([`canon_gate::spec_coverage::subject_change_ids`]'s last).
pub fn newest_change_of(
    repo: &Path,
    subject: &canon_model::SubjectId,
) -> Result<ChangeId, FlowError> {
    use canon_gate::spec_coverage::{latest_subjects, subject_change_ids};
    let registry = canon_policy::SchemaRegistry::load();
    let ctx = GateContext::load(GateCtx::from_repo(repo), &registry, chrono::Utc::now())?;
    let found = latest_subjects(&ctx)
        .into_iter()
        .find(|s| &s.subject_id == subject)
        .ok_or_else(|| FlowError::NoSubject(subject.as_str().to_string()))?;
    subject_change_ids(&ctx, found)
        .pop()
        .ok_or_else(|| FlowError::NoAdoptedChange(subject.as_str().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_refusals_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let change = ChangeId::parse("add-cart").unwrap();
        flow_tag_value(dir.path(), None, Some(&change), "F1").unwrap_err();
    }
}
