//! What a command about one change turns on (#374), found through a derived index so that no other change's file is opened.
//!
//! # What the index holds
//! [`canon_model::paths::RECORD_INDEX_FILE`] keeps, for every record file and every `.feature` file, the file system state it had when
//! it was read and what a question about *another* change needs of it: whether it reads, which change, scenario or
//! subject it names, and for evidence the few fields that say which lines are in force. It holds no record: what a
//! change's answer shows is read from the files, every time.
//!
//! # The records win
//! Every command lists and `stat`s all record files and opens those whose state differs from the index's, so a record
//! that was added, edited, replaced or made unreadable is noticed by the command that asks. A file that is gone, not a
//! database but one that does not parse, or written by another canon is built again. Whatever the index cannot vouch for,
//! it leaves alone: the kind is then read whole, as a read of every change reads it, and fails as that read fails. Nothing
//! that did not read is kept: every call opens such a file again, so a refusal that has passed does not stay. The state
//! noted for a file is the one taken before it was opened, and it is noted only when it is still that after the read.
//!
//! # Two processes
//! The file is written beside itself and renamed, so a reader sees one whole index. Of two writers one wins; what only
//! the other had read is read again.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use canon_model::layout::{split_key, split_stem, unescape};
use canon_model::{ChangeId, EvidenceViolation, ProjectId, RawRecord, RecordKind, ScenarioId};
use canon_store::evidence_files::{self, FileFacts};
use canon_store::fold::fold_latest_by_key;
use canon_store::git_tier::{GitTier, Listed, RecordNames, SharedRead};
use canon_store::outline::{ArchivedFacts, EvidenceOutline};
use canon_store::partition::content_digest;
use canon_store::snapshot::Snapshot;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::brief_check::{FlowError, FlowIndex, TaggedScenario, flow_indexes_over};

use crate::record_index::{ARCHIVE, File, Index, Swept, archive_names, listing};
pub(crate) use crate::record_index::{hold, wrote};

mod judged;
pub(crate) use judged::{Elsewhere, Judged};
pub(crate) mod of_scenario;

/// The kinds a read of the ledger opens. Evidence is apart: its files hold many records.
const KINDS: [RecordKind; 15] = [
    RecordKind::Change,
    RecordKind::ChangeState,
    RecordKind::ScenarioState,
    RecordKind::Subject,
    RecordKind::Review,
    RecordKind::Finding,
    RecordKind::Scenario,
    RecordKind::Divergence,
    RecordKind::StrategyItem,
    RecordKind::CiRun,
    RecordKind::Task,
    RecordKind::Run,
    RecordKind::Trajectory,
    RecordKind::WorkflowEvent,
    RecordKind::FindingSettlement,
];

/// What one record file says to a question about another change.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Keys {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    violation: Option<EvidenceViolation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    change: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scenario: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subject: Option<String>,
    /// The changes a subject lists, and those whose fixed blockers a review is the look at.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    changes: Vec<String>,
    /// The subjects a change lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    subjects: Vec<String>,
    /// The scenarios a finding names, and those that supersede a closed one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    scenarios: Vec<String>,
    /// A finding that was closed `fixed`: one a look at the fix can be asked of.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    first_fixed: bool,
    /// A scenario's tombstone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    removed: bool,
    /// What a scenario's index record is compared with its `.feature` file by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    indexed: Option<Indexed>,
    /// The id a review goes by: what a finding that states no stage names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review_id: Option<String>,
    /// The workflow versions it names: one nobody can find fails every check, whichever change's record names it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    versions: Vec<String>,
    /// The version of the scale a change was judged by, held as [`Self::versions`] are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scale: Option<String>,
    /// The operation a migration record says was promoted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    operation: Option<String>,
    /// The id of a workflow event, and that of the one it takes over from: of any change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<String>,
}

/// One generation of a scenario in the scenario index: what says which is the latest, and whether that one is as the
/// `.feature` files have the scenario.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Indexed {
    at: DateTime<Utc>,
    schema: u32,
    digest: String,
    /// [`crate::inventory::record_shape`].
    shape: String,
}

impl Keys {
    fn of(kind: RecordKind, read: Result<&RawRecord, EvidenceViolation>) -> Keys {
        let raw = match read {
            Ok(raw) => raw,
            Err(violation) => {
                return Keys {
                    violation: Some(violation),
                    ..Keys::default()
                };
            }
        };
        let text = |field: &str| raw.0[field].as_str().map(str::to_string);
        let list = |field: &str| {
            raw.0[field]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        };
        // a change written before 0.18 names its one subject as a string, which the model reads and a list does not
        let subjects = (kind == RecordKind::Change)
            .then(|| canon_model::Change::deserialize(&raw.0).ok())
            .flatten()
            .map_or_default(|change| {
                change
                    .subject_ids
                    .iter()
                    .map(|id| id.as_str().to_string())
                    .collect()
            });
        let changes = if kind == RecordKind::Review {
            raw.0["fixes_seen"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|seen| seen["finding"].as_str()?.split_once('#'))
                .map(|(change, _)| change.to_string())
                .collect()
        } else {
            list("change_ids")
        };
        let of_event = |field: &str| text(field).filter(|_| kind == RecordKind::WorkflowEvent);
        let versions = match kind {
            RecordKind::WorkflowEvent => vec![text("workflow"), text("successor")],
            RecordKind::Review | RecordKind::Finding => vec![text("workflow")],
            _ => Vec::new(),
        };
        let indexed = (kind == RecordKind::Scenario)
            .then(|| canon_model::Scenario::deserialize(&raw.0).ok())
            .flatten()
            .map(|scenario| Indexed {
                at: scenario.envelope.at,
                schema: scenario.envelope.schema,
                digest: content_digest(&raw.0),
                shape: crate::inventory::record_shape(&scenario),
            });
        Keys {
            indexed,
            violation: None,
            change: text("change_id"),
            project: text("project_id"),
            scenario: text("scenario_id"),
            subject: text("subject_id"),
            changes,
            subjects,
            scenarios: list(match kind {
                RecordKind::ScenarioState => "superseded_by",
                _ => "scenario_ids",
            }),
            first_fixed: !raw.0["first_fixed"].is_null(),
            removed: raw.0["removed"] == true,
            review_id: (kind == RecordKind::Review)
                .then(|| text("review_id"))
                .flatten(),
            versions: versions.into_iter().flatten().collect(),
            scale: (kind == RecordKind::WorkflowEvent && raw.0["event"] == "judge")
                .then(|| text("scale"))
                .flatten(),
            operation: None,
            event: of_event("event_id"),
            from: of_event("from"),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[expect(
    clippy::large_enum_variant,
    reason = "nearly every entry is a record's keys: a box would allocate once per record to shrink the few others"
)]
pub(crate) enum Facts {
    Record(Keys),
    Evidence(FileFacts),
    /// An evidence file of the archive: whom its lines name.
    Archived(ArchivedFacts),
    /// A subject or change record of the archive: what it says of a subject's first change.
    Adoption(Adoption),
    Feature(FeatureFacts),
}

/// What becomes of the bodies a sweep reads for the index.
#[derive(Debug, Clone, Copy)]
enum Bodies {
    /// This process remembers them, and opens no file again that a later question is about.
    Kept,
    /// Each goes once its facts are taken: for a sweep of far more records than the caller then judges.
    Dropped,
}

impl Bodies {
    /// What `of` makes of each file of `kind` at `paths`; `None` when one cannot be read.
    fn read<T: Send>(
        self,
        tier: &GitTier,
        kind: RecordKind,
        paths: &[&Path],
        of: impl Fn(Result<&RawRecord, EvidenceViolation>) -> T + Sync,
    ) -> Option<Vec<T>> {
        match self {
            Bodies::Kept => {
                let read = tier.read_files(kind, paths).ok()?;
                let facts = read
                    .iter()
                    .map(|read| of(read.as_deref().map_err(Clone::clone)));
                Some(facts.collect())
            }
            Bodies::Dropped => tier.each_of_files(kind, paths, of).ok(),
        }
    }
}

/// What an archived subject or change record says of when a subject first had a change.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Adoption {
    /// Why the record does not read; one that does not says nothing, and is opened again by the next call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    violation: Option<EvidenceViolation>,
    /// The subject the record is of, or those a change lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    subjects: Vec<String>,
    /// The changes a version of a subject lists, or the one the record is of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    changes: Vec<String>,
    /// When it was written, if it says of a subject that it has a change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<DateTime<Utc>>,
}

impl Adoption {
    fn of(kind: RecordKind, read: Result<&RawRecord, EvidenceViolation>) -> Adoption {
        let told = |violation| Adoption {
            violation,
            subjects: Vec::new(),
            changes: Vec::new(),
            at: None,
        };
        let raw = match read {
            Ok(raw) => raw,
            Err(violation) => return told(Some(violation)),
        };
        if kind == RecordKind::Subject {
            let Ok(subject) = canon_model::Subject::deserialize(&raw.0) else {
                return told(None);
            };
            let listed = subject.change_ids.iter();
            return Adoption {
                violation: None,
                at: (!subject.change_ids.is_empty()).then_some(subject.envelope.at),
                changes: listed.map(|id| id.as_str().to_string()).collect(),
                subjects: vec![subject.subject_id.as_str().to_string()],
            };
        }
        let Ok(change) = canon_model::Change::deserialize(&raw.0) else {
            return told(None);
        };
        let listed = change.subject_ids.iter();
        Adoption {
            violation: None,
            at: Some(change.envelope.at),
            changes: vec![change.change_id.as_str().to_string()],
            subjects: listed.map(|id| id.as_str().to_string()).collect(),
        }
    }
}

/// What one `.feature` file says.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct FeatureFacts {
    /// The scenarios that point at a flow step.
    tagged: Vec<TaggedScenario>,
    /// [`crate::inventory::file_shapes`].
    shapes: Vec<(String, String)>,
}

impl Facts {
    /// Whether what was read is all there: a file that did not read, whole or in part, is not kept.
    pub(crate) fn sound(&self) -> bool {
        match self {
            Facts::Record(keys) => keys.violation.is_none(),
            Facts::Evidence(facts) => facts.is_sound(),
            // one that is not sound says so, and is opened whenever it is asked about
            Facts::Archived(_) | Facts::Feature(_) => true,
            Facts::Adoption(adoption) => adoption.violation.is_none(),
        }
    }
}

fn keys(file: &Swept) -> Option<&Keys> {
    match &file.entry.facts {
        Facts::Record(keys) => Some(keys),
        _ => None,
    }
}

/// The `.feature` files of the spec roots and the flow tags in each.
pub(crate) type Features = HashMap<PathBuf, Vec<TaggedScenario>>;

/// The flow indexes [`crate::brief_check::FlowScenarios`] walks the spec roots for, over the scans already taken.
pub(crate) fn flows(
    repo: &Path,
    states: &[canon_model::ScenarioState],
    features: &Features,
) -> Result<BTreeMap<String, FlowIndex>, FlowError> {
    flow_indexes_over(repo, states, |path, each| {
        for scenario in features.get(path).into_iter().flatten() {
            each(
                &scenario.id,
                &scenario.title,
                scenario.failure,
                &scenario.flows,
            );
        }
    })
}

/// The evidence of a change: the records in force that name it, each with its file, and all that does not read.
pub(crate) type Evidence = (Vec<(PathBuf, Arc<RawRecord>)>, Vec<EvidenceViolation>);

/// A scenario the scenario index holds as live, whatever subject owns it.
pub(crate) struct OnRecord {
    pub project: ProjectId,
    pub scenario: ScenarioId,
    /// A closing record names it.
    pub closed: bool,
}

/// What one change's read takes from the repository. A part that is `None` is read whole, as a read of every change does.
pub(crate) struct Scope {
    /// The records [`canon_gate::GateContext`] loads over: of each kind those the change turns on, and every file that
    /// does not read. A kind not held is scanned when asked for.
    pub records: Snapshot,
    pub reviews: Option<Vec<PathBuf>>,
    pub findings: Option<Vec<PathBuf>>,
    pub states: Option<Vec<PathBuf>>,
    pub evidence: Option<Evidence>,
    pub features: Option<Features>,
    /// Every scenario on record, of which the records picked hold only some: what an id is known by, and a new number
    /// is taken beside.
    pub on_record: Option<Vec<OnRecord>>,
    /// What the index knows of the evidence files, for a write to open none it need not.
    pub outline: Option<Arc<EvidenceOutline>>,
}

/// Which records of a change a scope picks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Of {
    /// Those its view shows and its checks turn on.
    Change,
    /// Those of every subject it belongs to: what its next steps are worked out from.
    Subjects,
}

/// What a pick starts from.
#[derive(Clone, Copy)]
enum Start<'a> {
    Changes(&'a [ChangeId]),
    Scenarios(&'a [ScenarioId]),
    /// The scenarios of a spec root on record that the second says a batch names.
    Batch(&'a ProjectId, &'a dyn Fn(&str) -> bool),
}

/// The changes, scenarios and subjects records are picked by.
#[derive(Default)]
struct Picks {
    /// The change asked about, and for [`Of::Subjects`] every change of its subjects.
    changes: BTreeSet<String>,
    /// Changes of which only the decisions are picked: named by a `@flow:` tag of a picked scenario, since a closed one
    /// sets the scenario aside.
    named: BTreeSet<String>,
    /// The scenarios tagged with a flow step of [`Self::changes`], retired ones included.
    tagged: BTreeSet<String>,
    /// [`Self::tagged`], those the picked subjects own and those the changes' evidence names.
    scenarios: BTreeSet<String>,
    /// The scenarios whose reviews are picked.
    reviewed: BTreeSet<String>,
    /// The subjects that list the change, or that it lists.
    subjects: BTreeSet<String>,
    /// Every subject that holds one of [`Self::changes`]: whether one of those shipped is read off their versions.
    history: BTreeSet<String>,
    /// What [`Self::widen_to_surfaces`] adds: the subjects of every scenario on the surfaces of the picked ones, and the
    /// scenarios whose closing is asked about.
    owners: BTreeSet<String>,
    closed: BTreeSet<String>,
    /// The changes a workflow event of [`Self::changes`] takes over a step from ([`Self::widen_to_handing`]).
    handing: BTreeSet<String>,
}

fn among(held: Option<&String>, set: &BTreeSet<String>) -> bool {
    held.is_some_and(|value| set.contains(value))
}

/// The `<area>.<surface>` of the scenario `id`.
fn surface(id: &str) -> Option<&str> {
    id.rsplit_once('.').map(|(surface, _)| surface)
}

fn surfaces(scenarios: &BTreeSet<String>) -> BTreeSet<&str> {
    scenarios.iter().filter_map(|id| surface(id)).collect()
}

impl Picks {
    /// Fills the sets but those the evidence adds to, from what `records` says of each other.
    fn join<'k>(
        &mut self,
        from: Start<'_>,
        of: Of,
        records: impl Iterator<Item = (RecordKind, &'k Keys)> + Clone,
        flows: &BTreeMap<String, FlowIndex>,
        features: &Features,
    ) {
        // the changes the pick starts from
        let mut first: BTreeSet<String> = BTreeSet::new();
        match from {
            Start::Batch(..) => unreachable!("read() names a batch's scenarios first"),
            Start::Changes(changes) => {
                first.extend(changes.iter().map(|change| change.as_str().to_string()));
            }
            Start::Scenarios(ids) => {
                self.scenarios
                    .extend(ids.iter().map(|id| id.as_str().to_string()));
                // the changes a flow tag or a finding that names one ties to them, and the subjects that own them
                first.extend(
                    flows
                        .iter()
                        .filter(|(_, steps)| {
                            steps
                                .values()
                                .flatten()
                                .any(|scenario| self.scenarios.contains(&scenario.id))
                        })
                        .map(|(change, _)| change.clone()),
                );
                for (kind, keys) in records.clone() {
                    match kind {
                        RecordKind::Scenario if among(keys.scenario.as_ref(), &self.scenarios) => {
                            self.subjects.extend(keys.subject.iter().cloned());
                        }
                        // a fixed blocker of any change that names one can ask for a look at it
                        RecordKind::Finding
                            if keys.first_fixed
                                && keys.scenarios.iter().any(|id| self.scenarios.contains(id)) =>
                        {
                            first.extend(keys.change.iter().cloned());
                        }
                        _ => {}
                    }
                }
            }
        }
        self.changes.extend(first.iter().cloned());
        for (kind, keys) in records.clone() {
            match kind {
                RecordKind::Change if among(keys.change.as_ref(), &first) => {
                    self.subjects.extend(keys.subjects.iter().cloned());
                }
                RecordKind::Subject if keys.changes.iter().any(|id| first.contains(id)) => {
                    self.subjects.extend(keys.subject.iter().cloned());
                }
                _ => {}
            }
        }
        if of == Of::Subjects {
            for (kind, keys) in records.clone() {
                match kind {
                    RecordKind::Subject if among(keys.subject.as_ref(), &self.subjects) => {
                        self.changes.extend(keys.changes.iter().cloned());
                    }
                    RecordKind::Change
                        if keys.subjects.iter().any(|id| self.subjects.contains(id)) =>
                    {
                        self.changes.extend(keys.change.iter().cloned());
                    }
                    RecordKind::Scenario if among(keys.subject.as_ref(), &self.subjects) => {
                        self.scenarios.extend(keys.scenario.iter().cloned());
                    }
                    _ => {}
                }
            }
            for (kind, keys) in records.clone() {
                match kind {
                    RecordKind::Subject
                        if keys.changes.iter().any(|id| self.changes.contains(id)) =>
                    {
                        self.history.extend(keys.subject.iter().cloned());
                    }
                    RecordKind::Change if among(keys.change.as_ref(), &self.changes) => {
                        self.history.extend(keys.subjects.iter().cloned());
                    }
                    _ => {}
                }
            }
            self.widen_to_looks(records);
        }
        self.tagged = self
            .changes
            .iter()
            .filter_map(|change| flows.get(change))
            .flat_map(|steps| steps.values().flatten())
            .map(|scenario| scenario.id.clone())
            .collect();
        self.scenarios.extend(self.tagged.iter().cloned());
        if of == Of::Subjects {
            self.name_tagged(features);
        }
    }

    /// A dropped or deferred change sets the scenarios it made aside, which frees their numbers: the decisions on every
    /// change tagged on a surface of a picked scenario are asked about.
    fn name_tagged(&mut self, features: &Features) {
        let surfaces = surfaces(&self.scenarios);
        let named = features
            .values()
            .flatten()
            .filter(|scenario| surface(&scenario.id).is_some_and(|of| surfaces.contains(of)))
            .flat_map(|scenario| &scenario.flows)
            .filter_map(|tag| tag.rsplit_once('.'))
            .map(|(change, _)| change.to_string())
            .collect();
        self.named = named;
    }

    /// A clause of the policy judges a surface by every scenario on it, and a scenario by where its subject stands: the
    /// subjects of all of them are asked about, and whether each was closed. A closed scenario names those that supersede it,
    /// which may lead back to it.
    fn widen_to_surfaces<'k>(
        &mut self,
        records: impl Iterator<Item = (RecordKind, &'k Keys)> + Clone,
        features: &Features,
    ) {
        self.name_tagged(features);
        let surfaces = surfaces(&self.scenarios);
        let mut asked: Vec<&str> = self.scenarios.iter().map(String::as_str).collect();
        let mut owners = BTreeSet::new();
        let mut successors: HashMap<&str, Vec<&str>> = HashMap::new();
        for (kind, keys) in records {
            let Some(id) = keys.scenario.as_deref() else {
                continue;
            };
            match kind {
                RecordKind::Scenario if surface(id).is_some_and(|of| surfaces.contains(of)) => {
                    asked.push(id);
                    owners.extend(keys.subject.iter().cloned());
                }
                RecordKind::ScenarioState => {
                    let next = successors.entry(id).or_default();
                    next.extend(keys.scenarios.iter().map(String::as_str));
                }
                _ => {}
            }
        }
        let mut closed = BTreeSet::new();
        while let Some(id) = asked.pop() {
            if closed.insert(id.to_string()) {
                asked.extend(successors.get(id).into_iter().flatten());
            }
        }
        self.owners = owners;
        self.closed = closed;
    }

    /// A step taken over from another change is judged by the events of that one.
    fn widen_to_handing<'k>(
        &mut self,
        records: impl Iterator<Item = (RecordKind, &'k Keys)> + Clone,
    ) {
        let events = records.filter(|(kind, _)| *kind == RecordKind::WorkflowEvent);
        let from: BTreeSet<&str> = events
            .clone()
            .filter(|(_, keys)| among(keys.change.as_ref(), &self.changes))
            .filter_map(|(_, keys)| keys.from.as_deref())
            .collect();
        self.handing = events
            .filter(|(_, keys)| keys.event.as_deref().is_some_and(|id| from.contains(id)))
            .filter_map(|(_, keys)| keys.change.clone())
            .collect();
    }

    /// What a fixed finding of a picked change can ask a look about spans every subject that holds the change, and what
    /// the finding names; no other shared change widens what is picked.
    fn widen_to_looks<'k>(
        &mut self,
        records: impl Iterator<Item = (RecordKind, &'k Keys)> + Clone,
    ) {
        let mut asked: BTreeSet<&str> = BTreeSet::new();
        for (kind, keys) in records.clone() {
            if kind == RecordKind::Finding
                && keys.first_fixed
                && among(keys.change.as_ref(), &self.changes)
            {
                asked.extend(keys.change.as_deref());
                self.scenarios.extend(keys.scenarios.iter().cloned());
            }
        }
        if asked.is_empty() {
            return;
        }
        let mut holders: BTreeSet<&str> = BTreeSet::new();
        for (kind, keys) in records.clone() {
            match kind {
                RecordKind::Subject
                    if keys.changes.iter().any(|id| asked.contains(id.as_str())) =>
                {
                    holders.extend(keys.subject.as_deref());
                }
                RecordKind::Change
                    if keys.change.as_deref().is_some_and(|id| asked.contains(id)) =>
                {
                    holders.extend(keys.subjects.iter().map(String::as_str));
                }
                _ => {}
            }
        }
        for (kind, keys) in records {
            if kind == RecordKind::Scenario
                && keys
                    .subject
                    .as_deref()
                    .is_some_and(|subject| holders.contains(subject))
            {
                self.scenarios.extend(keys.scenario.iter().cloned());
            }
        }
    }

    fn takes(&self, kind: RecordKind, keys: &Keys) -> bool {
        let change = among(keys.change.as_ref(), &self.changes);
        match kind {
            RecordKind::Change | RecordKind::Finding | RecordKind::FindingSettlement => change,
            RecordKind::WorkflowEvent => change || among(keys.change.as_ref(), &self.handing),
            RecordKind::ChangeState => change || among(keys.change.as_ref(), &self.named),
            RecordKind::Review => {
                change
                    || among(keys.scenario.as_ref(), &self.reviewed)
                    || keys.changes.iter().any(|id| self.changes.contains(id))
            }
            RecordKind::Scenario | RecordKind::Divergence => {
                among(keys.scenario.as_ref(), &self.scenarios)
            }
            RecordKind::ScenarioState => [&self.scenarios, &self.closed]
                .into_iter()
                .any(|of| among(keys.scenario.as_ref(), of)),
            RecordKind::Subject => [&self.subjects, &self.history, &self.owners]
                .into_iter()
                .any(|of| among(keys.subject.as_ref(), of)),
            RecordKind::CiRun => true,
            _ => false,
        }
    }

    /// Whether the archived review or finding named `key` can be one a question about the changes reads: a review of one
    /// or of a picked scenario, a finding of one, or a name that tells no owner.
    fn takes_archived(&self, kind: RecordKind, key: &str) -> bool {
        let changes: Vec<&str> = self.changes.iter().map(String::as_str).collect();
        crate::round_cap::may_be_of(kind, key, &changes)
            || (kind == RecordKind::Review
                && split_key(key)
                    .and_then(|(_, rest)| split_key(rest))
                    .is_some_and(|(axis, id)| {
                        axis == "scenario"
                            && unescape(id).is_some_and(|id| self.reviewed.contains(&id))
                    }))
    }
}

/// The records of `files` that `takes` picks and every violation the sweep holds of the others, as one scan of `kind`
/// would return them for those files.
fn read_picked(
    tier: &GitTier,
    kind: RecordKind,
    files: &[Swept],
    takes: impl Fn(usize, &Keys) -> bool,
) -> Option<SharedRead> {
    let mut read = SharedRead::default();
    let mut picked = Vec::new();
    for (at, file) in files.iter().enumerate() {
        let keys = keys(file)?;
        match &keys.violation {
            Some(violation) => read.violations.push(violation.clone()),
            None if takes(at, keys) => picked.push(file.path.as_path()),
            None => {}
        }
    }
    for loaded in tier.read_files(kind, &picked).ok()? {
        match loaded {
            Ok(raw) => read.records.push(raw),
            Err(violation) => read.violations.push(violation),
        }
    }
    Some(read)
}

/// The files a part of the change's view reads of a kind: the change's, and every one that does not read, since its name
/// may say it is the change's.
fn viewed(tier: &GitTier, kind: RecordKind, files: &[Swept], picks: &Picks) -> Vec<PathBuf> {
    let mut viewed: Vec<PathBuf> = files
        .iter()
        .filter(|file| {
            file.path.extension().is_some_and(|e| e == "json")
                && keys(file)
                    .is_some_and(|keys| keys.violation.is_some() || picks.takes(kind, keys))
        })
        .map(|file| tier.root().join(&file.path))
        .collect();
    viewed.sort();
    viewed
}

/// The scenario index files the gate asks about: every version of the picked scenarios, and, when none of those is live,
/// one that is, since an index that holds no live scenario at all judges evidence differently.
fn picked_scenarios(files: &[Swept], picks: &Picks) -> HashSet<usize> {
    // per scenario of a project: whether its index has it live, and its files
    type Versions = (bool, Vec<usize>);
    let mut live: BTreeMap<(&Option<String>, &Option<String>), Versions> = BTreeMap::new();
    for (at, file) in files.iter().enumerate() {
        let Some(keys) = keys(file).filter(|keys| keys.violation.is_none()) else {
            continue;
        };
        let held = live
            .entry((&keys.project, &keys.scenario))
            .or_insert((true, Vec::new()));
        held.0 &= !keys.removed;
        held.1.push(at);
    }
    let asked = |scenario: &Option<String>| {
        scenario
            .as_ref()
            .is_some_and(|id| picks.scenarios.contains(id))
    };
    let mut picked: HashSet<usize> = live
        .iter()
        .filter(|((_, scenario), _)| asked(scenario))
        .flat_map(|(_, (_, at))| at.iter().copied())
        .collect();
    if !live
        .iter()
        .any(|((_, scenario), (live, _))| *live && asked(scenario))
    {
        match live.values().find(|(live, _)| *live) {
            Some((_, at)) => picked.extend(at.iter().copied()),
            // no key is surely live: the gate reads them all to tell
            None => picked.extend(live.values().flat_map(|(_, at)| at.iter().copied())),
        }
    }
    picked
}

impl Scope {
    /// Every record: nothing read yet, and each part walks its kind.
    pub fn whole(ledger: &Path) -> Scope {
        Scope {
            records: Snapshot::new(ledger),
            reviews: None,
            findings: None,
            states: None,
            evidence: None,
            features: None,
            on_record: None,
            outline: None,
        }
    }

    /// What the read of `change` takes from `repo`, whose ledger is `ledger`.
    pub fn of(repo: &Path, ledger: &Path, change: &ChangeId) -> Scope {
        let from = Start::Changes(std::slice::from_ref(change));
        Scope::read(repo, ledger, from, Of::Change).0
    }

    /// What the next steps after a write about `change` are worked out from: the records of the subjects it belongs to.
    /// `None` when they cannot be told apart, or the scenario index lags the `.feature` files: the status then refreshes
    /// it from every record.
    pub fn of_subjects(repo: &Path, ledger: &Path, change: &ChangeId) -> Option<Scope> {
        Scope::picked(repo, ledger, Start::Changes(std::slice::from_ref(change)))
    }

    /// [`Self::of_subjects`] for a write about scenarios: the records of the subjects that own them and of the changes
    /// their flow tags and findings name. `None` also when no subject is found: the steps of every subject are then kept.
    pub fn of_scenarios(repo: &Path, ledger: &Path, scenarios: &[ScenarioId]) -> Option<Scope> {
        Scope::picked(repo, ledger, Start::Scenarios(scenarios))
    }

    /// [`Self::of_scenarios`] for a batch: the scenarios of `project` on record that `named` says it names. Its answer
    /// also lists the evidenced scenarios it did not name, so the evidence, the scenario index and the decisions on
    /// scenarios and changes are read whole.
    pub fn of_batch(
        repo: &Path,
        ledger: &Path,
        project: &ProjectId,
        named: &dyn Fn(&str) -> bool,
    ) -> Option<Scope> {
        Scope::picked(repo, ledger, Start::Batch(project, named))
    }

    fn picked(repo: &Path, ledger: &Path, from: Start<'_>) -> Option<Scope> {
        let (scope, picked) = Scope::read(repo, ledger, from, Of::Subjects);
        (picked && scope.on_record.is_some()).then_some(scope)
    }

    /// The scope, and whether its records were picked.
    fn read(repo: &Path, ledger: &Path, from: Start<'_>, of: Of) -> (Scope, bool) {
        // what a test compares a picked read with; a release build does not look
        #[cfg(debug_assertions)]
        if std::env::var_os("CANON_TEST_WHOLE_READ").is_some() {
            return (Scope::whole(ledger), false);
        }
        let tier = GitTier::new(ledger);
        let mut index = Index::open(repo);
        let mut scope = Scope::whole(ledger);
        let mut picked = false;
        // the archive's reviews, swept only for a finding that states no stage
        let mut superseded = Vec::new();

        let features = sweep_features(repo, &mut index);
        let found: Option<Features> = features.as_ref().map(|files| tagged_in(repo, files));
        let by_change = found
            .as_ref()
            .and_then(|found| flows(repo, &[], found).ok());

        let ledger_kinds: Vec<(RecordKind, Option<Vec<Swept>>)> = KINDS
            .into_iter()
            .map(|kind| {
                (
                    kind,
                    sweep_kind(&mut index, &tier, "ledger", kind, Bodies::Kept),
                )
            })
            .collect();
        // swept whether or not records can be picked, so that the index holds it for the next call
        let mut evidence = sweep_evidence(&tier, &mut index);
        scope.on_record = on_record(&ledger_kinds);
        let batch: Vec<ScenarioId>;
        let (from, whole): (Start<'_>, &[RecordKind]) = match from {
            Start::Batch(project, named) => {
                batch = scope
                    .on_record
                    .iter()
                    .flatten()
                    .filter(|on| &on.project == project && named(on.scenario.as_str()))
                    .map(|on| on.scenario.clone())
                    .collect();
                (
                    Start::Scenarios(&batch),
                    &[
                        RecordKind::Evidence,
                        RecordKind::Scenario,
                        RecordKind::ScenarioState,
                        RecordKind::ChangeState,
                    ],
                )
            }
            from => (from, &[]),
        };

        // the next steps of some records are those of all of them only while the scenario index needs no refresh
        let usable = of == Of::Change
            || features.as_deref().is_some_and(|features| {
                ledger_kinds.iter().any(|(kind, files)| {
                    *kind == RecordKind::Scenario
                        && files
                            .as_deref()
                            .is_some_and(|files| index_current(repo, files, features))
                })
            });
        // without the change's scenarios no record can be told to be another change's
        if let (true, Some(found), Some(by_change)) = (usable, found, by_change) {
            let mut picks = Picks::default();
            let records = ledger_kinds.iter().flat_map(|(kind, files)| {
                files
                    .iter()
                    .flatten()
                    .filter_map(keys)
                    .map(move |keys| (*kind, keys))
            });
            picks.join(from, of, records, &by_change, &found);
            scope.features = Some(found);
            if let Some((records, violations)) =
                evidence.as_mut().and_then(|(files, violations)| {
                    let records = evidence_picked(&tier, files, &mut picks, violations)?;
                    Some((records, std::mem::take(violations)))
                })
            {
                picked = true;
                if !whole.contains(&RecordKind::Evidence) {
                    scope.records.hold_ledger(
                        RecordKind::Evidence,
                        SharedRead {
                            records: records.iter().map(|(_, raw)| Arc::clone(raw)).collect(),
                            violations: violations.clone(),
                        },
                    );
                    scope.evidence = Some((records, violations));
                }
                picks.reviewed = match of {
                    Of::Change => picks.tagged.clone(),
                    Of::Subjects => picks.scenarios.clone(),
                };
                superseded = scope.hold(&tier, &mut index, &picks, &ledger_kinds, whole);
            }
        }

        let evidence = evidence.map_or_default(|(files, _)| files);
        let mut swept: Vec<&[Swept]> = ledger_kinds
            .iter()
            .filter_map(|(_, files)| files.as_deref())
            .collect();
        swept.extend(features.as_deref());
        swept.push(&evidence);
        swept.push(&superseded);
        index.save(repo, &swept);
        // a write opens no evidence file for what the index knows of it
        if picked && of == Of::Subjects {
            let outline = Arc::new(outline(repo, ledger, evidence));
            scope.records.set_outline(Arc::clone(&outline));
            scope.outline = Some(outline);
        }
        (scope, picked)
    }

    /// Reads the picked records of the swept kinds into [`Self::records`], and notes the files the view reads; a kind of
    /// `whole` is left to be read whole. The archived reviews it swept into `index` are returned.
    fn hold(
        &mut self,
        tier: &GitTier,
        index: &mut Index,
        picks: &Picks,
        ledger_kinds: &[(RecordKind, Option<Vec<Swept>>)],
        whole: &[RecordKind],
    ) -> Vec<Swept> {
        let mut reads = Vec::new();
        let mut reviews = None;
        for (kind, files) in ledger_kinds {
            let Some(files) = files.as_ref().filter(|_| !whole.contains(kind)) else {
                continue;
            };
            match kind {
                RecordKind::Review => {
                    self.reviews = Some(viewed(tier, *kind, files, picks));
                    // read below, once the findings say which other reviews they name
                    reviews = Some(files);
                    continue;
                }
                RecordKind::Finding => self.findings = Some(viewed(tier, *kind, files, picks)),
                RecordKind::ChangeState => self.states = Some(viewed(tier, *kind, files, picks)),
                _ => {}
            }
            let scenarios = (*kind == RecordKind::Scenario).then(|| picked_scenarios(files, picks));
            let read = read_picked(tier, *kind, files, |at, keys| match &scenarios {
                Some(picked) => picked.contains(&at),
                None => picks.takes(*kind, keys),
            });
            if let Some(read) = read {
                reads.push((*kind, read));
            }
        }
        // The archive is opened only when a check asks for a kind. Its superseded reviews and findings are told apart by
        // name; its other kinds are read as a read of every change reads them.
        let archived = |kind, named: &HashSet<String>| {
            let mut names = archive_names(tier, kind)?;
            names.retain(|key| picks.takes_archived(kind, key) || named.contains(key));
            Some(names)
        };
        let findings = archived(RecordKind::Finding, &HashSet::new());
        let mut swept = Vec::new();
        let superseded = match reviews {
            Some(files) => {
                let held = reads
                    .iter()
                    .find(|(kind, _)| *kind == RecordKind::Finding)
                    .map(|(_, read)| read);
                let written = ledger_kinds
                    .iter()
                    .find(|(kind, _)| *kind == RecordKind::Finding)
                    .and_then(|(_, files)| files.as_deref())
                    .unwrap_or_default();
                let earlier = (written, findings.as_ref());
                let staged = staged_reviews(tier, index, files, picks, held, earlier, &mut swept);
                staged.and_then(|(read, named)| {
                    reads.push((RecordKind::Review, read));
                    archived(RecordKind::Review, &named)
                })
            }
            // every review of the ledger is then read, and the archive's with them
            None => None,
        };
        for (kind, read) in reads {
            self.records.hold_ledger(kind, read);
        }
        for (kind, names) in [
            (RecordKind::Review, superseded),
            (RecordKind::Finding, findings),
        ] {
            if let Some(names) = names {
                self.records.keep_archive_to(kind, names);
            }
        }
        swept
    }
}

/// The reviews to hold: the picked ones of the ledger, and every review a finding that states no stage names, as one
/// written before 0.61 takes its stage from it. With them the name keys of the archived reviews so named, and the
/// archive's reviews in `swept`. `None` when a named review is on neither side, or a file does not read: every review is
/// then read.
///
/// `findings` are the picked ones of the ledger; `earlier` is every finding file of the ledger and the names of the
/// archived findings asked about.
fn staged_reviews(
    tier: &GitTier,
    index: &mut Index,
    files: &[Swept],
    picks: &Picks,
    findings: Option<&SharedRead>,
    earlier: (&[Swept], Option<&RecordNames>),
    swept: &mut Vec<Swept>,
) -> Option<(SharedRead, HashSet<String>)> {
    // an archived version of a finding the ledger holds names the review that one names, and is not opened for it
    let (written, archived) = earlier;
    let written: HashSet<&str> = written
        .iter()
        .filter_map(|file| name_key(&file.path))
        .collect();
    let archived = match archived {
        Some(names) => Some(names.read(|key| !written.contains(key)).ok()?),
        None => None,
    };
    let named: HashSet<&str> = findings
        .into_iter()
        .chain(&archived)
        .flat_map(|read| &read.records)
        .filter(|raw| raw.0.get("stage").is_none())
        .filter_map(|raw| raw.0["review_id"].as_str())
        .collect();
    let goes_by_one = |file: &Keys| {
        file.review_id
            .as_deref()
            .is_some_and(|id| named.contains(id))
    };
    if let Some(archive) = tier.archive_tier().filter(|_| !named.is_empty()) {
        *swept = sweep_kind(index, &archive, ARCHIVE, RecordKind::Review, Bodies::Kept)?;
        index.forget("archive/kind=review/");
    }
    let found: HashSet<&str> = files
        .iter()
        .chain(swept.iter())
        .filter_map(|file| keys(file)?.review_id.as_deref())
        .collect();
    if !named.iter().all(|id| found.contains(id)) {
        return None;
    }
    let below = swept
        .iter()
        .filter(|file| keys(file).is_some_and(goes_by_one))
        .filter_map(|file| name_key(&file.path))
        .map(str::to_string)
        .collect();
    let read = read_picked(tier, RecordKind::Review, files, |_, keys| {
        picks.takes(RecordKind::Review, keys) || goes_by_one(keys)
    })?;
    Some((read, below))
}

/// The name of the record at `path` without its digest: what its versions share.
fn name_key(path: &Path) -> Option<&str> {
    let stem = path.file_name()?.to_str()?.strip_suffix(".json")?;
    Some(split_stem(stem)?.0)
}

/// The files of `kind` in `tier`, the `side` of the records, with what the index knows of each; `None` when one that
/// changed does not read.
fn sweep_kind(
    index: &mut Index,
    tier: &GitTier,
    side: &str,
    kind: RecordKind,
    bodies: Bodies,
) -> Option<Vec<Swept>> {
    let listed = listing(tier, kind)?;
    index.sweep(side, tier.root(), &listed.files, |paths| {
        bodies.read(tier, kind, paths, |read| {
            Facts::Record(Keys::of(kind, read))
        })
    })
}

/// The latest generation of each scenario of `records`, those removed left out: what it is compared with its `.feature`
/// file by, by `(project, scenario)`.
fn live_scenarios(records: &[Swept]) -> BTreeMap<(&str, &str), &str> {
    let generations = records.iter().filter_map(keys).filter_map(|keys| {
        let key = (keys.project.as_deref()?, keys.scenario.as_deref()?);
        Some((key, keys.indexed.as_ref()?, keys.removed))
    });
    fold_latest_by_key(
        generations,
        |(key, ..)| *key,
        |(_, indexed, _)| indexed.at,
        |(_, indexed, _)| indexed.schema,
        |(_, indexed, _)| indexed.digest.as_str(),
    )
    .into_iter()
    .filter(|(_, (_, _, removed))| !removed)
    .map(|(key, (_, indexed, _))| (key, indexed.shape.as_str()))
    .collect()
}

/// The scenarios on record; `None` unless every kind of `ledger_kinds` was swept, as one that was not may refuse a read
/// of every record.
fn on_record(ledger_kinds: &[(RecordKind, Option<Vec<Swept>>)]) -> Option<Vec<OnRecord>> {
    let mut records: &[Swept] = &[];
    let mut closed = BTreeSet::new();
    for (kind, files) in ledger_kinds {
        let files = files.as_deref()?;
        match kind {
            RecordKind::Scenario => records = files,
            RecordKind::ScenarioState => closed.extend(
                files
                    .iter()
                    .filter_map(keys)
                    .filter_map(|keys| Some((keys.project.as_deref()?, keys.scenario.as_deref()?))),
            ),
            _ => {}
        }
    }
    let on_record = live_scenarios(records).into_keys().filter_map(|key| {
        Some(OnRecord {
            project: ProjectId::parse(key.0).ok()?,
            scenario: ScenarioId::parse(key.1).ok()?,
            closed: closed.contains(&key),
        })
    });
    Some(on_record.collect())
}

/// Whether the scenario index, whose record files are `records`, holds what the `.feature` files `features` say.
fn index_current(repo: &Path, records: &[Swept], features: &[Swept]) -> bool {
    let live = live_scenarios(records);
    let shapes: HashMap<PathBuf, &[(String, String)]> = features
        .iter()
        .filter_map(|file| match &file.entry.facts {
            Facts::Feature(facts) => Some((repo.join(&file.path), facts.shapes.as_slice())),
            _ => None,
        })
        .collect();
    crate::inventory::index_is_current(repo, &live, &shapes)
}

/// Whether the derived index alone tells that the scenario index holds what the `.feature` files say: no record file is
/// opened. `false` also when it cannot tell, as when a record changed since it was indexed.
pub(crate) fn scenario_index_vouched(repo: &Path, ledger: &Path) -> bool {
    #[cfg(debug_assertions)]
    if std::env::var_os("CANON_TEST_WHOLE_READ").is_some() {
        return false;
    }
    let mut index = Index::open(repo);
    let tier = GitTier::new(ledger);
    let Some(features) = sweep_features(repo, &mut index) else {
        return false;
    };
    listing(&tier, RecordKind::Scenario)
        .and_then(|listed| index.sweep("ledger", tier.root(), &listed.files, |_| None))
        .is_some_and(|records| index_current(repo, &records, &features))
}

/// The flow tags of the `.feature` files `files` of `repo`.
fn tagged_in(repo: &Path, files: &[Swept]) -> Features {
    files
        .iter()
        .filter_map(|file| match &file.entry.facts {
            Facts::Feature(facts) => Some((repo.join(&file.path), facts.tagged.clone())),
            _ => None,
        })
        .collect()
}

/// The `.feature` files of the spec roots of `repo`, swept; `None` when the roots cannot be told, which the flow rules
/// then say themselves.
fn sweep_features(repo: &Path, index: &mut Index) -> Option<Vec<Swept>> {
    let roots = crate::inventory::load_spec_roots(&repo.join("canon.yaml")).ok()?;
    let mut listed = Vec::new();
    let mut seen = HashSet::new();
    for path in roots
        .iter()
        .flat_map(|root| canon_fmt::util::feature_files(&root.root))
    {
        // one that cannot be asked about is not listed: the flow rules skip a file they cannot read
        let Ok(metadata) = std::fs::metadata(&path) else {
            continue;
        };
        if seen.insert(path.clone()) {
            listed.push(File::of(Listed {
                // from the repository, where it lies in it, so the index does not depend on how the repository was named
                relative: path
                    .strip_prefix(repo)
                    .map(Path::to_path_buf)
                    .unwrap_or(path),
                metadata,
            }));
        }
    }
    index.sweep("spec", repo, &listed, |paths| {
        paths
            .iter()
            .map(|path| {
                let path = repo.join(path);
                Some(Facts::Feature(FeatureFacts {
                    tagged: TaggedScenario::of_file(&path)?,
                    shapes: crate::inventory::file_shapes(&path),
                }))
            })
            .collect()
    })
}

/// The evidence files of the ledger as the index has them, and what of them cannot be listed.
fn sweep_evidence(
    tier: &GitTier,
    index: &mut Index,
) -> Option<(Vec<Swept>, Vec<EvidenceViolation>)> {
    // a root with no archive beside it counts every line, and holds no history worth an index
    tier.archive_tier()?;
    let listed = listing(tier, RecordKind::Evidence)?;
    let files = index.sweep("ledger", tier.root(), &listed.files, |paths| {
        tier.evidence_facts(paths, Facts::Evidence).ok()
    })?;
    Some((files, listed.refused.clone()))
}

/// Whom each evidence file of the archive names, as the index has it: a file it does not is read once, and kept.
/// `None` when they cannot be listed, and a write then reads them itself.
fn archived_evidence(repo: &Path, ledger: &Path) -> Option<HashMap<PathBuf, ArchivedFacts>> {
    let archive = GitTier::new(ledger).archive_tier()?;
    let mut index = Index::open(repo);
    let files = sweep_archived_evidence(&archive, &mut index)?;
    index.save_part(repo, "archive/kind=evidence/", &files);
    Some(archived_facts(files))
}

fn sweep_archived_evidence(archive: &GitTier, index: &mut Index) -> Option<Vec<Swept>> {
    let listed = listing(archive, RecordKind::Evidence)?;
    index.sweep(ARCHIVE, archive.root(), &listed.files, |paths| {
        archive
            .evidence_facts(paths, |facts| Facts::Archived(ArchivedFacts::of(&facts)))
            .ok()
    })
}

fn archived_facts(files: Vec<Swept>) -> HashMap<PathBuf, ArchivedFacts> {
    files
        .into_iter()
        .filter_map(|file| match &file.entry.facts {
            Facts::Archived(facts) => Some((file.path, facts.clone())),
            _ => None,
        })
        .collect()
}

/// Of each subject, when the archived versions of subject and change records have it first adopt a change.
fn adoptions(repo: &Path, ledger: &Path) -> Option<HashMap<String, DateTime<Utc>>> {
    let archive = GitTier::new(ledger).archive_tier()?;
    let mut adopted: HashMap<String, DateTime<Utc>> = HashMap::new();
    for (kind, prefix) in [
        (RecordKind::Subject, "archive/kind=subject/"),
        (RecordKind::Change, "archive/kind=change/"),
    ] {
        let mut index = Index::open(repo);
        let files = sweep_adoptions(&archive, &mut index, kind, Bodies::Kept)?;
        index.save_part(repo, prefix, &files);
        note_adoptions(&files, &mut adopted);
    }
    Some(adopted)
}

/// The archived records of `kind`, a subject's or a change's, with what each says of an adoption.
fn sweep_adoptions(
    archive: &GitTier,
    index: &mut Index,
    kind: RecordKind,
    bodies: Bodies,
) -> Option<Vec<Swept>> {
    let listed = listing(archive, kind)?;
    index.sweep(ARCHIVE, archive.root(), &listed.files, |paths| {
        bodies.read(archive, kind, paths, |read| {
            Facts::Adoption(Adoption::of(kind, read))
        })
    })
}

/// Lowers each subject in `adopted` to the earliest adoption `files` tell of.
fn note_adoptions(files: &[Swept], adopted: &mut HashMap<String, DateTime<Utc>>) {
    for file in files {
        if let Facts::Adoption(Adoption {
            subjects,
            at: Some(at),
            ..
        }) = &file.entry.facts
        {
            for subject in subjects {
                let held = adopted.entry(subject.clone()).or_insert(*at);
                *held = (*held).min(*at);
            }
        }
    }
}

/// What is known of the evidence files: the ledger's as swept, the archive's when first asked about.
fn outline(repo: &Path, ledger: &Path, swept: Vec<Swept>) -> EvidenceOutline {
    let of = (repo.to_path_buf(), ledger.to_path_buf());
    let again = of.clone();
    EvidenceOutline {
        ledger: ledger_facts(swept),
        archive: LazyLock::new(Box::new(move || archived_evidence(&of.0, &of.1))),
        adopted: LazyLock::new(Box::new(move || adoptions(&again.0, &again.1))),
    }
}

fn ledger_facts(files: Vec<Swept>) -> HashMap<PathBuf, FileFacts> {
    files
        .into_iter()
        .filter_map(|file| match &file.entry.facts {
            Facts::Evidence(facts) => Some((file.path, facts.clone())),
            _ => None,
        })
        .collect()
}

/// The evidence in force that names the change or its scenarios, read from the files that hold it alone.
fn evidence_picked(
    tier: &GitTier,
    files: &[Swept],
    picks: &mut Picks,
    violations: &mut Vec<EvidenceViolation>,
) -> Option<Vec<(PathBuf, Arc<RawRecord>)>> {
    let facts: Vec<&FileFacts> = files
        .iter()
        .map(|file| match &file.entry.facts {
            Facts::Evidence(facts) => Some(facts),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let in_force = evidence_files::in_force_of(&facts).ok()?;
    violations.extend(in_force.violations);
    // those of the scenarios picked so far; what they name is added below
    let wanted_scenarios = picks.scenarios.clone();
    let owned: Vec<(usize, &evidence_files::LineFacts)> = in_force
        .lines
        .into_iter()
        .filter(|(_, line)| {
            let (task, scenario) = line.subjects();
            task.and_then(|task| task.split_once('#'))
                .is_some_and(|(change, _)| picks.changes.contains(change))
                || scenario.is_some_and(|id| wanted_scenarios.contains(id))
        })
        .collect();
    let mut records = Vec::with_capacity(owned.len());
    for of_file in owned.chunk_by(|a, b| a.0 == b.0) {
        let path = &files[of_file[0].0].path;
        let wanted: Vec<&evidence_files::LineFacts> =
            of_file.iter().map(|(_, line)| *line).collect();
        picks.scenarios.extend(
            wanted
                .iter()
                .filter_map(|line| line.subjects().1.map(str::to_string)),
        );
        for loaded in tier
            .evidence_lines(path, facts[of_file[0].0], &wanted)
            .ok()?
        {
            match loaded {
                Ok(raw) => records.push((path.clone(), Arc::new(raw))),
                Err(violation) => violations.push(violation),
            }
        }
    }
    Some(records)
}
