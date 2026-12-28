//! What a command about one change turns on (#374), found through a derived index so that no other change's file is opened.
//!
//! # What the index holds
//! [`paths::RECORD_INDEX_FILE`] keeps, for every record file and every `.feature` file, the file system state it had when
//! it was read and what a question about *another* change needs of it: whether it reads, which change, scenario or
//! subject it names, and for evidence the few fields that say which lines are in force. It holds no record: what a
//! change's answer shows is read from the files, every time.
//!
//! # The records win
//! Every call lists and `stat`s all record files and opens those whose state differs from the index's, so a record
//! that was added, edited, replaced or made unreadable is noticed by the call that asks. A file that is gone, not a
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
use canon_model::{
    paths, ChangeId, EvidenceViolation, ProjectId, RawRecord, RecordKind, ScenarioId,
};
use canon_store::evidence_files::{self, FileFacts};
use canon_store::fold::fold_latest_by_key;
use canon_store::git_tier::{GitTier, Listed, RecordNames, SharedRead};
use canon_store::outline::{ArchivedFacts, EvidenceOutline};
use canon_store::partition::content_digest;
use canon_store::snapshot::Snapshot;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::brief_check::{flow_indexes_over, FlowError, FlowIndex, TaggedScenario};

/// What an index has to say of itself to be read: this canon, and this shape of its facts.
const MADE_BY: &str = concat!("canon ", env!("CARGO_PKG_VERSION"), " records 9");

/// A file younger than this is read and not kept: a rewrite within one tick of its time would leave its state as it was.
const SETTLE: std::time::Duration = canon_store::git_tier::FileStamp::SETTLE;

/// The kinds a read of the ledger opens. Evidence is apart: its files hold many records.
const KINDS: [RecordKind; 14] = [
    RecordKind::Change,
    RecordKind::ChangeState,
    RecordKind::ScenarioState,
    RecordKind::Subject,
    RecordKind::Review,
    RecordKind::Finding,
    RecordKind::Scenario,
    RecordKind::Divergence,
    RecordKind::StrategyItem,
    RecordKind::Task,
    RecordKind::Run,
    RecordKind::Trajectory,
    RecordKind::WorkflowEvent,
    RecordKind::FindingSettlement,
];

/// The state of a file that must be unchanged for what was read from it to hold: length, time of change to its bytes and
/// to its entry, and which file it is. Off Unix there is no time of change to the entry and no file identity, so a
/// rewrite in place that keeps the length and the modification time is not seen there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp(u64, i64, i64, u64);

impl Stamp {
    /// The stamp, and whether the file has been left alone long enough for it to be kept.
    fn of(metadata: &std::fs::Metadata) -> (Stamp, bool) {
        let nanos = |time: std::io::Result<std::time::SystemTime>| {
            time.ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|since| i64::try_from(since.as_nanos()).ok())
                .unwrap_or_default()
        };
        let settled = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= SETTLE);
        #[cfg(unix)]
        let (changed, file) = {
            use std::os::unix::fs::MetadataExt as _;
            (
                metadata
                    .ctime()
                    .saturating_mul(1_000_000_000)
                    .saturating_add(metadata.ctime_nsec()),
                metadata.ino(),
            )
        };
        #[cfg(not(unix))]
        let (changed, file) = (nanos(metadata.created()), 0);
        (
            Stamp(metadata.len(), nanos(metadata.modified()), changed, file),
            settled,
        )
    }
}

/// What one record file says to a question about another change.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Keys {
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
    /// The scenarios a finding names.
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
}

/// One generation of a scenario in the scenario index: what says which is the latest, and whether that one is as the
/// `.feature` files have the scenario.
#[derive(Debug, Serialize, Deserialize)]
struct Indexed {
    at: DateTime<Utc>,
    schema: u32,
    digest: String,
    /// [`crate::inventory::record_shape`].
    shape: String,
}

impl Keys {
    fn of(kind: RecordKind, read: Result<Arc<RawRecord>, EvidenceViolation>) -> Keys {
        let raw = match read {
            Ok(raw) => raw,
            Err(violation) => {
                return Keys {
                    violation: Some(violation),
                    ..Keys::default()
                }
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
            scenarios: list("scenario_ids"),
            first_fixed: !raw.0["first_fixed"].is_null(),
            removed: raw.0["removed"] == true,
            review_id: (kind == RecordKind::Review)
                .then(|| text("review_id"))
                .flatten(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[expect(
    clippy::large_enum_variant,
    reason = "nearly every entry is a record's keys: a box would allocate once per record to shrink the few others"
)]
enum Facts {
    Record(Keys),
    Evidence(FileFacts),
    /// An evidence file of the archive: whom its lines name.
    Archived(ArchivedFacts),
    /// A subject or change record of the archive: what it says of a subject's first change.
    Adoption(Adoption),
    Feature(FeatureFacts),
}

/// What an archived subject or change record says of when a subject first had a change.
#[derive(Debug, Serialize, Deserialize)]
struct Adoption {
    /// Whether the record read; one that did not says nothing, and is opened again by the next call.
    read: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    subjects: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<DateTime<Utc>>,
}

impl Adoption {
    fn of(kind: RecordKind, read: Result<Arc<RawRecord>, EvidenceViolation>) -> Adoption {
        let Ok(raw) = read else {
            return Adoption {
                read: false,
                subjects: Vec::new(),
                at: None,
            };
        };
        let (subjects, at) = if kind == RecordKind::Subject {
            canon_model::Subject::deserialize(&raw.0)
                .ok()
                .filter(|subject| !subject.change_ids.is_empty())
                .map(|subject| {
                    let id = subject.subject_id.as_str().to_string();
                    (vec![id], subject.envelope.at)
                })
                .unzip()
        } else {
            canon_model::Change::deserialize(&raw.0)
                .ok()
                .map(|change| {
                    let ids = change
                        .subject_ids
                        .iter()
                        .map(|id| id.as_str().to_string())
                        .collect();
                    (ids, change.envelope.at)
                })
                .unzip()
        };
        Adoption {
            read: true,
            subjects: subjects.unwrap_or_default(),
            at,
        }
    }
}

/// What one `.feature` file says.
#[derive(Debug, Serialize, Deserialize)]
struct FeatureFacts {
    /// The scenarios that point at a flow step.
    tagged: Vec<TaggedScenario>,
    /// [`crate::inventory::file_shapes`].
    shapes: Vec<(String, String)>,
}

impl Facts {
    /// Whether what was read is all there: a file that did not read, whole or in part, is not kept.
    fn sound(&self) -> bool {
        match self {
            Facts::Record(keys) => keys.violation.is_none(),
            Facts::Evidence(facts) => facts.is_sound(),
            // one that is not sound says so, and is opened whenever it is asked about
            Facts::Archived(_) | Facts::Feature(_) => true,
            Facts::Adoption(adoption) => adoption.read,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    stamp: Stamp,
    facts: Facts,
}

#[derive(Debug, Default, Deserialize)]
struct Held {
    made_by: String,
    files: HashMap<String, Entry>,
}

/// One file of a sweep: its name in the index, its path as the tier names it, and what it says.
struct Swept {
    name: String,
    path: PathBuf,
    entry: Entry,
    settled: bool,
}

/// The index of one call: what was held, what this call has confirmed or read, and whether to write it back.
#[derive(Default)]
struct Index {
    held: HashMap<String, Entry>,
    dirty: bool,
}

impl Index {
    fn open(repo: &Path) -> Index {
        let held = canon_store::eio::read(repo.join(paths::RECORD_INDEX_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Held>(&bytes).ok())
            .filter(|held| held.made_by == MADE_BY);
        Index {
            dirty: held.is_none(),
            held: held.map_or_default(|held| held.files),
        }
    }

    /// The facts of `listed`, paths below `root`, in its order: the held ones of each file that has not changed, and `read`
    /// for the others, all asked at once. `None` when `read` has no answer.
    fn sweep(
        &mut self,
        side: &str,
        root: &Path,
        listed: Vec<Listed>,
        read: impl FnOnce(&[&Path]) -> Option<Vec<Facts>>,
    ) -> Option<Vec<Swept>> {
        let mut swept = Vec::with_capacity(listed.len());
        let mut changed = Vec::new();
        for file in listed {
            let name = format!("{side}/{}", file.relative.display());
            let (stamp, settled) = Stamp::of(&file.metadata);
            match self.held.remove(&name) {
                Some(entry) if entry.stamp == stamp => swept.push(Some(Swept {
                    name,
                    path: file.relative,
                    entry,
                    settled,
                })),
                _ => {
                    changed.push((swept.len(), name, file.relative, stamp, settled));
                    swept.push(None);
                }
            }
        }
        if !changed.is_empty() {
            let paths: Vec<&Path> = changed.iter().map(|change| change.2.as_path()).collect();
            let facts = read(&paths)?;
            for ((at, name, path, stamp, settled), facts) in changed.into_iter().zip(facts) {
                // one changed while it was read may have given its old content: the next call reads it again
                let settled = settled
                    && facts.sound()
                    && std::fs::metadata(root.join(&path))
                        .is_ok_and(|after| Stamp::of(&after).0 == stamp);
                self.dirty |= settled;
                swept[at] = Some(Swept {
                    name,
                    path,
                    entry: Entry { stamp, facts },
                    settled,
                });
            }
        }
        Some(swept.into_iter().flatten().collect())
    }

    /// Writes the index back when a file was read, added or removed: `swept` in place of all it held but the archive's,
    /// which [`Self::save_part`] sweeps.
    fn save(mut self, repo: &Path, swept: &[&[Swept]]) {
        let archived: Vec<(String, Entry)> = self
            .held
            .extract_if(|name, _| name.starts_with("archive/"))
            .collect();
        // what is still held stands for a file that is gone
        if !self.dirty && self.held.is_empty() {
            return;
        }
        let swept = swept.iter().copied().flatten();
        Index::write(repo, swept, &archived);
    }

    /// [`Self::save`] after a sweep of the files under `prefix` alone: what is held of any other file stays.
    fn save_part(mut self, repo: &Path, prefix: &str, swept: &[Swept]) {
        let gone = self
            .held
            .extract_if(|name, _| name.starts_with(prefix))
            .count();
        if !self.dirty && gone == 0 {
            return;
        }
        let kept: Vec<(String, Entry)> = self.held.into_iter().collect();
        Index::write(repo, swept.iter(), &kept);
    }

    /// An index that cannot be written is built again next time.
    fn write<'a>(repo: &Path, swept: impl Iterator<Item = &'a Swept>, kept: &'a [(String, Entry)]) {
        #[derive(Serialize)]
        struct Written<'a> {
            made_by: &'a str,
            files: HashMap<&'a str, &'a Entry>,
        }
        let files = swept
            .filter(|file| file.settled)
            .map(|file| (file.name.as_str(), &file.entry))
            .chain(kept.iter().map(|(name, entry)| (name.as_str(), entry)))
            .collect();
        let written = Written {
            made_by: MADE_BY,
            files,
        };
        let file = repo.join(paths::RECORD_INDEX_FILE);
        let (Some(dir), Ok(bytes)) = (file.parent(), serde_json::to_vec(&written)) else {
            return;
        };
        if crate::search::index::prepare_dir(dir).is_ok() {
            let _unwritten = canon_store::atomic::write_rebuildable(&file, &bytes);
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
    Change(&'a ChangeId),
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
}

fn among(held: Option<&String>, set: &BTreeSet<String>) -> bool {
    held.is_some_and(|value| set.contains(value))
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
            Start::Change(change) => {
                first.insert(change.as_str().to_string());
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
            // A dropped or deferred change sets the scenarios it made aside, which frees their numbers: the decisions on
            // every change tagged on a surface of a picked scenario are asked about.
            let surfaces: BTreeSet<&str> = self
                .scenarios
                .iter()
                .filter_map(|id| id.rsplit_once('.'))
                .map(|(surface, _)| surface)
                .collect();
            self.named = features
                .values()
                .flatten()
                .filter(|scenario| {
                    scenario
                        .id
                        .rsplit_once('.')
                        .is_some_and(|(surface, _)| surfaces.contains(surface))
                })
                .flat_map(|scenario| &scenario.flows)
                .filter_map(|tag| tag.rsplit_once('.'))
                .map(|(change, _)| change.to_string())
                .collect();
        }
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
            RecordKind::Change
            | RecordKind::Finding
            | RecordKind::WorkflowEvent
            | RecordKind::FindingSettlement => change,
            RecordKind::ChangeState => change || among(keys.change.as_ref(), &self.named),
            RecordKind::Review => {
                change
                    || among(keys.scenario.as_ref(), &self.reviewed)
                    || keys.changes.iter().any(|id| self.changes.contains(id))
            }
            RecordKind::ScenarioState | RecordKind::Scenario | RecordKind::Divergence => {
                among(keys.scenario.as_ref(), &self.scenarios)
            }
            RecordKind::Subject => {
                among(keys.subject.as_ref(), &self.subjects)
                    || among(keys.subject.as_ref(), &self.history)
            }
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
        Scope::read(repo, ledger, Start::Change(change), Of::Change).0
    }

    /// What the next steps after a write about `change` are worked out from: the records of the subjects it belongs to.
    /// `None` when they cannot be told apart, or the scenario index lags the `.feature` files: the status then refreshes
    /// it from every record.
    pub fn of_subjects(repo: &Path, ledger: &Path, change: &ChangeId) -> Option<Scope> {
        Scope::picked(repo, ledger, Start::Change(change))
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
        let found: Option<Features> = features.as_ref().map(|files| {
            files
                .iter()
                .filter_map(|file| match &file.entry.facts {
                    Facts::Feature(facts) => Some((repo.join(&file.path), facts.tagged.clone())),
                    _ => None,
                })
                .collect()
        });
        let by_change = found
            .as_ref()
            .and_then(|found| flows(repo, &[], found).ok());

        let ledger_kinds: Vec<(RecordKind, Option<Vec<Swept>>)> = KINDS
            .into_iter()
            .map(|kind| (kind, sweep_kind(&mut index, &tier, "ledger", kind)))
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
            let mut names = tier.archive_names(kind).ok()?;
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
        *swept = sweep_kind(index, &archive, "archive", RecordKind::Review)?;
        // what is still held of them stands for a file that is gone
        let held = index.held.len();
        index
            .held
            .retain(|name, _| !name.starts_with("archive/kind=review/"));
        index.dirty |= index.held.len() != held;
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
) -> Option<Vec<Swept>> {
    index.sweep(side, tier.root(), tier.listed(kind).ok()?, |paths| {
        Some(
            tier.read_files(kind, paths)
                .ok()?
                .into_iter()
                .map(|read| Facts::Record(Keys::of(kind, read)))
                .collect(),
        )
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
    tier.listed(RecordKind::Scenario)
        .ok()
        .and_then(|listed| index.sweep("ledger", tier.root(), listed, |_| None))
        .is_some_and(|records| index_current(repo, &records, &features))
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
            listed.push(Listed {
                // from the repository, where it lies in it, so the index does not depend on how the repository was named
                relative: path
                    .strip_prefix(repo)
                    .map(Path::to_path_buf)
                    .unwrap_or(path),
                metadata,
            });
        }
    }
    index.sweep("spec", repo, listed, |paths| {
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
    let (listed, violations) = tier.evidence_listed().ok()?;
    let files = index.sweep("ledger", tier.root(), listed, |paths| {
        Some(
            tier.evidence_facts(paths)
                .ok()?
                .into_iter()
                .map(Facts::Evidence)
                .collect(),
        )
    })?;
    Some((files, violations))
}

/// Whom each evidence file of the archive names, as the index has it: a file it does not is read once, and kept.
/// `None` when they cannot be listed, and a write then reads them itself.
fn archived_evidence(repo: &Path, ledger: &Path) -> Option<HashMap<PathBuf, ArchivedFacts>> {
    let archive = GitTier::new(ledger).archive_tier()?;
    let mut index = Index::open(repo);
    let (listed, _) = archive.evidence_listed().ok()?;
    let files = index.sweep("archive", archive.root(), listed, |paths| {
        Some(
            archive
                .evidence_facts(paths)
                .ok()?
                .iter()
                .map(|facts| Facts::Archived(ArchivedFacts::of(facts)))
                .collect(),
        )
    })?;
    index.save_part(repo, "archive/kind=evidence/", &files);
    Some(
        files
            .into_iter()
            .filter_map(|file| match file.entry.facts {
                Facts::Archived(facts) => Some((file.path, facts)),
                _ => None,
            })
            .collect(),
    )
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
        let files = index.sweep(
            "archive",
            archive.root(),
            archive.listed(kind).ok()?,
            |paths| {
                Some(
                    archive
                        .read_files(kind, paths)
                        .ok()?
                        .into_iter()
                        .map(|read| Facts::Adoption(Adoption::of(kind, read)))
                        .collect(),
                )
            },
        )?;
        index.save_part(repo, prefix, &files);
        for file in files {
            if let Facts::Adoption(Adoption {
                subjects,
                at: Some(at),
                ..
            }) = file.entry.facts
            {
                for subject in subjects {
                    let held = adopted.entry(subject).or_insert(at);
                    *held = (*held).min(at);
                }
            }
        }
    }
    Some(adopted)
}

/// What is known of the evidence files: the ledger's as swept, the archive's when first asked about.
fn outline(repo: &Path, ledger: &Path, swept: Vec<Swept>) -> EvidenceOutline {
    let of = (repo.to_path_buf(), ledger.to_path_buf());
    let again = of.clone();
    EvidenceOutline {
        ledger: swept
            .into_iter()
            .filter_map(|file| match file.entry.facts {
                Facts::Evidence(facts) => Some((file.path, facts)),
                _ => None,
            })
            .collect(),
        archive: LazyLock::new(Box::new(move || archived_evidence(&of.0, &of.1))),
        adopted: LazyLock::new(Box::new(move || adoptions(&again.0, &again.1))),
    }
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
        for loaded in tier.evidence_lines(path, &wanted).ok()? {
            match loaded {
                Ok(raw) => records.push((path.clone(), Arc::new(raw))),
                Err(violation) => violations.push(violation),
            }
        }
    }
    Some(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_changed_while_it_was_read_is_not_noted() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.json");
        std::fs::write(&file, "{}").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - 30 * SETTLE)
            .unwrap();
        let listed = || {
            vec![Listed {
                relative: PathBuf::from("a.json"),
                metadata: std::fs::metadata(&file).unwrap(),
            }]
        };
        let facts = |paths: &[&Path]| {
            Some(
                paths
                    .iter()
                    .map(|_| Facts::Record(Keys::default()))
                    .collect(),
            )
        };

        let quiet = Index::default()
            .sweep("ledger", dir.path(), listed(), facts)
            .unwrap();
        assert!(quiet[0].settled);

        let rewritten = Index::default()
            .sweep("ledger", dir.path(), listed(), |paths| {
                std::fs::write(&file, "{ }").unwrap();
                facts(paths)
            })
            .unwrap();
        assert!(!rewritten[0].settled);
    }
}
