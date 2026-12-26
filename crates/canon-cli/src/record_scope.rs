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
use std::sync::Arc;

use canon_model::layout::{split_key, unescape};
use canon_model::{paths, ChangeId, EvidenceViolation, RawRecord, RecordKind};
use canon_store::evidence_files::{self, FileFacts};
use canon_store::git_tier::{GitTier, Listed, SharedRead};
use canon_store::snapshot::Snapshot;
use serde::{Deserialize, Serialize};

use crate::brief_check::{flow_indexes_over, FlowError, FlowIndex, TaggedScenario};

/// What an index has to say of itself to be read: this canon, and this shape of its facts.
const MADE_BY: &str = concat!("canon ", env!("CARGO_PKG_VERSION"), " records 1");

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

/// The kinds whose archived versions say whether a change shipped.
const HISTORY: [RecordKind; 2] = [RecordKind::Subject, RecordKind::ChangeState];

/// The state of a file that must be unchanged for what was read from it to hold: length, time of change to its bytes and
/// to its entry, and which file it is.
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
    /// The changes a subject lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    changes: Vec<String>,
    /// The subjects a change lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    subjects: Vec<String>,
    /// A scenario's tombstone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    removed: bool,
}

impl Keys {
    fn of(read: Result<Arc<RawRecord>, EvidenceViolation>) -> Keys {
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
        Keys {
            violation: None,
            change: text("change_id"),
            project: text("project_id"),
            scenario: text("scenario_id"),
            subject: text("subject_id"),
            changes: list("change_ids"),
            subjects: list("subject_ids"),
            removed: raw.0["removed"] == true,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
enum Facts {
    Record(Keys),
    Evidence(FileFacts),
    Feature(Vec<TaggedScenario>),
}

impl Facts {
    /// Whether what was read is all there: a file that did not read, whole or in part, is not kept.
    fn sound(&self) -> bool {
        match self {
            Facts::Record(keys) => keys.violation.is_none(),
            Facts::Evidence(facts) => facts.is_sound(),
            Facts::Feature(_) => true,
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

    /// Writes the index back when a file was read, added or removed. One that cannot be written is built again next time.
    fn save(self, repo: &Path, swept: impl Iterator<Item = Swept>) {
        #[derive(Serialize)]
        struct Written<'a> {
            made_by: &'a str,
            files: HashMap<String, Entry>,
        }
        // what is still held stands for a file that is gone
        if !self.dirty && self.held.is_empty() {
            return;
        }
        let files = swept
            .filter(|file| file.settled)
            .map(|file| (file.name, file.entry))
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
}

/// The change and the scenarios its records are picked by.
struct Picks<'a> {
    change: &'a str,
    /// The scenarios tagged with a flow step of the change, retired ones included.
    tagged: BTreeSet<String>,
    /// [`Self::tagged`] and those the change's evidence names.
    scenarios: BTreeSet<String>,
    /// The subjects that list the change, or that it lists.
    subjects: BTreeSet<String>,
}

impl Picks<'_> {
    fn takes(&self, kind: RecordKind, keys: &Keys) -> bool {
        let change = keys.change.as_deref() == Some(self.change);
        let among = |held: &Option<String>, set: &BTreeSet<String>| {
            held.as_ref().is_some_and(|value| set.contains(value))
        };
        match kind {
            RecordKind::Change
            | RecordKind::ChangeState
            | RecordKind::Finding
            | RecordKind::WorkflowEvent => change,
            RecordKind::Review => change || among(&keys.scenario, &self.tagged),
            RecordKind::ScenarioState | RecordKind::Scenario => {
                among(&keys.scenario, &self.scenarios)
            }
            RecordKind::Subject => among(&keys.subject, &self.subjects),
            _ => false,
        }
    }

    /// Whether the archived review or finding named `key` can be one a question about the change reads: a review of it or
    /// of its scenarios, a finding of its, or a name that tells no owner.
    fn takes_archived(&self, kind: RecordKind, key: &str) -> bool {
        crate::round_cap::may_be_of(kind, key, &[self.change])
            || (kind == RecordKind::Review
                && split_key(key)
                    .and_then(|(_, rest)| split_key(rest))
                    .is_some_and(|(axis, id)| {
                        axis == "scenario"
                            && unescape(id).is_some_and(|id| self.tagged.contains(&id))
                    }))
    }
}

/// Whether every review that a finding of `findings` takes its stage from is among `reviews`. A finding written before
/// 0.61 states no stage and names a review, which may be another change's.
fn stages_told(findings: &[&SharedRead], reviews: &[&SharedRead]) -> bool {
    let id = |raw: &Arc<RawRecord>| raw.0["review_id"].as_str().map(str::to_string);
    let mut named = findings
        .iter()
        .flat_map(|read| &read.records)
        .filter(|raw| raw.0.get("stage").is_none())
        .filter_map(id)
        .peekable();
    if named.peek().is_none() {
        return true;
    }
    let held: HashSet<String> = reviews
        .iter()
        .flat_map(|read| &read.records)
        .filter_map(id)
        .collect();
    named.all(|review| held.contains(&review))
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
fn viewed(tier: &GitTier, kind: RecordKind, files: &[Swept], picks: &Picks<'_>) -> Vec<PathBuf> {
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
fn picked_scenarios(files: &[Swept], picks: &Picks<'_>) -> HashSet<usize> {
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
        }
    }

    /// What the read of `change` takes from `repo`, whose ledger is `ledger`.
    pub fn of(repo: &Path, ledger: &Path, change: &ChangeId) -> Scope {
        let tier = GitTier::new(ledger);
        let mut index = Index::open(repo);
        let mut picks = Picks {
            change: change.as_str(),
            tagged: BTreeSet::new(),
            scenarios: BTreeSet::new(),
            subjects: BTreeSet::new(),
        };
        let mut scope = Scope::whole(ledger);
        let mut swept = Vec::new();

        let features = sweep_features(repo, &mut index);
        if let Some(files) = &features {
            let found: Features = files
                .iter()
                .filter_map(|file| match &file.entry.facts {
                    Facts::Feature(tagged) => Some((repo.join(&file.path), tagged.clone())),
                    _ => None,
                })
                .collect();
            if let Ok(mut by_change) = flows(repo, &[], &found) {
                picks.tagged = by_change
                    .remove(change.as_str())
                    .unwrap_or_default()
                    .into_values()
                    .flatten()
                    .map(|scenario| scenario.id)
                    .collect();
                scope.features = Some(found);
            }
        }
        picks.scenarios.clone_from(&picks.tagged);

        // without the change's scenarios no record can be told to be another change's
        if scope.features.is_some() {
            scope.evidence = evidence_of(&tier, &mut index, &mut picks, &mut swept);
        }
        if let Some((records, violations)) = &scope.evidence {
            scope.records.hold_ledger(
                RecordKind::Evidence,
                SharedRead {
                    records: records.iter().map(|(_, raw)| Arc::clone(raw)).collect(),
                    violations: violations.clone(),
                },
            );
        }

        let sweep_kind = |index: &mut Index, tier: &GitTier, side: &str, kind: RecordKind| {
            index.sweep(side, tier.root(), tier.listed(kind).ok()?, |paths| {
                Some(
                    tier.read_files(kind, paths)
                        .ok()?
                        .into_iter()
                        .map(|read| Facts::Record(Keys::of(read)))
                        .collect(),
                )
            })
        };
        let ledger_kinds: Vec<(RecordKind, Option<Vec<Swept>>)> = KINDS
            .into_iter()
            .map(|kind| (kind, sweep_kind(&mut index, &tier, "ledger", kind)))
            .collect();
        let archive = tier.archive_tier();
        let archive_kinds: Vec<(RecordKind, Option<Vec<Swept>>)> = archive
            .iter()
            .flat_map(|archive| {
                HISTORY.map(|kind| (kind, sweep_kind(&mut index, archive, "archive", kind)))
            })
            .collect();

        for (kind, files) in ledger_kinds.iter().chain(&archive_kinds) {
            for keys in files.iter().flatten().filter_map(keys) {
                match kind {
                    RecordKind::Change if keys.change.as_deref() == Some(picks.change) => {
                        picks.subjects.extend(keys.subjects.iter().cloned());
                    }
                    RecordKind::Subject if keys.changes.iter().any(|id| id == picks.change) => {
                        picks.subjects.extend(keys.subject.iter().cloned());
                    }
                    _ => {}
                }
            }
        }

        if scope.evidence.is_some() {
            let mut ledger_reads = Vec::new();
            for (kind, files) in &ledger_kinds {
                let Some(files) = files else {
                    continue;
                };
                let scenarios =
                    (*kind == RecordKind::Scenario).then(|| picked_scenarios(files, &picks));
                let read = read_picked(&tier, *kind, files, |at, keys| match &scenarios {
                    Some(picked) => picked.contains(&at),
                    None => picks.takes(*kind, keys),
                });
                if let Some(read) = read {
                    ledger_reads.push((*kind, read));
                }
                match kind {
                    RecordKind::Review => {
                        scope.reviews = Some(viewed(&tier, *kind, files, &picks));
                    }
                    RecordKind::Finding => {
                        scope.findings = Some(viewed(&tier, *kind, files, &picks));
                    }
                    RecordKind::ChangeState => {
                        scope.states = Some(viewed(&tier, *kind, files, &picks));
                    }
                    _ => {}
                }
            }
            let mut archive_reads = Vec::new();
            for (kind, files) in &archive_kinds {
                let (Some(archive), Some(files)) = (&archive, files) else {
                    continue;
                };
                if let Some(read) =
                    read_picked(archive, *kind, files, |_, keys| picks.takes(*kind, keys))
                {
                    archive_reads.push((*kind, read));
                }
            }
            // the archive's superseded reviews and findings are told apart by name, and are not in the index
            for kind in [RecordKind::Review, RecordKind::Finding] {
                let read = tier
                    .archive_names(kind)
                    .and_then(|names| names.read(|key| picks.takes_archived(kind, key)));
                if let Ok(read) = read {
                    archive_reads.push((kind, read));
                }
            }
            let of = |wanted: RecordKind| {
                ledger_reads
                    .iter()
                    .chain(&archive_reads)
                    .filter(|(kind, _)| *kind == wanted)
                    .map(|(_, read)| read)
                    .collect::<Vec<_>>()
            };
            if !stages_told(&of(RecordKind::Finding), &of(RecordKind::Review)) {
                ledger_reads.retain(|(kind, _)| *kind != RecordKind::Review);
                archive_reads.retain(|(kind, _)| *kind != RecordKind::Review);
            }
            for (kind, read) in ledger_reads {
                scope.records.hold_ledger(kind, read);
            }
            for (kind, read) in archive_reads {
                scope.records.hold_archive(kind, read);
            }
        }

        swept.extend(features.into_iter().flatten());
        swept.extend(
            ledger_kinds
                .into_iter()
                .chain(archive_kinds)
                .filter_map(|(_, files)| files)
                .flatten(),
        );
        index.save(repo, swept.into_iter());
        scope
    }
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
            .map(|path| TaggedScenario::of_file(&repo.join(path)).map(Facts::Feature))
            .collect()
    })
}

/// The evidence in force that names the change or its scenarios, read from the files that hold it alone.
fn evidence_of(
    tier: &GitTier,
    index: &mut Index,
    picks: &mut Picks<'_>,
    swept: &mut Vec<Swept>,
) -> Option<Evidence> {
    // a root with no archive beside it counts every line, and holds no history worth an index
    tier.archive_tier()?;
    let (listed, mut violations) = tier.evidence_listed().ok()?;
    let files = index.sweep("ledger", tier.root(), listed, |paths| {
        Some(
            tier.evidence_facts(paths)
                .ok()?
                .into_iter()
                .map(Facts::Evidence)
                .collect(),
        )
    })?;
    let records = evidence_picked(tier, &files, picks, &mut violations);
    swept.extend(files);
    Some((records?, violations))
}

fn evidence_picked(
    tier: &GitTier,
    files: &[Swept],
    picks: &mut Picks<'_>,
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
    let owned: Vec<(usize, &evidence_files::LineFacts)> = in_force
        .lines
        .into_iter()
        .filter(|(_, line)| {
            let (task, scenario) = line.subjects();
            task.and_then(|task| task.split_once('#'))
                .is_some_and(|(change, _)| change == picks.change)
                || scenario.is_some_and(|id| picks.tagged.contains(id))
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
