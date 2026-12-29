//! What the check of a pull request reads (`canon gate check --pull-request`): the records its verdict on the linked changes
//! turns on, and every file that does not read, whoever's it is.
//!
//! # What is opened
//! The records of the linked changes and of every change of their subjects, of the scenarios those own or a `@flow:` tag
//! gives them, and what no file name or line gives to anyone. Of the other scenarios on the surfaces of those, whose cases
//! count for the surface: their subjects, and whether they were closed. The archive's records are picked by the same measure.
//! The rest is known by the index alone.
//!
//! # What of the rest still counts
//! The gate keeps what is held against a name nobody knows, so a change some record names and no record or brief is of is
//! read as a linked one is. Every file that does not read is told, and [`crate::pull_request::Scope`] says which of them hold the
//! pull request. The index keeps no such file, so each is opened by every call. What the sound records of the others name, a
//! version of a workflow among it, [`Elsewhere`] tells. Where a workflow somebody follows has no definition that holds, the gate
//! holds it by the name of the workflow against each change that follows it, and every record is read.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use canon_model::{ChangeId, EvidenceViolation, FailureClass, RecordKind};
use canon_store::evidence_files::FileFacts;
use canon_store::git_tier::{GitTier, SharedRead};
use canon_store::outline::{EvidenceNames, EvidenceOutline};
use canon_store::snapshot::Snapshot;

use super::{
    archived_facts, flows, index_current, keys, ledger_facts, note_adoptions, read_picked,
    sweep_adoptions, sweep_archived_evidence, sweep_evidence, sweep_features, sweep_kind,
    tagged_in, Bodies, Facts, Keys, Of, Picks, Start, KINDS,
};
use crate::record_index::{listing, Index, Swept, ARCHIVE, BESIDE};

/// The kinds of the ledger that are read for damage alone; only this check does, so the index names them apart.
const DAMAGE_ALONE: [RecordKind; 5] = [
    RecordKind::PreservationEvent,
    RecordKind::WorkEvent,
    RecordKind::ItemEvent,
    RecordKind::DirectiveEvent,
    RecordKind::MilestoneEvent,
];

/// The records a check of some changes reads (module doc).
pub(crate) struct Judged {
    pub(crate) records: Snapshot,
    /// The operations the migration records say were promoted.
    pub(crate) promoted: BTreeSet<String>,
    pub(crate) elsewhere: Elsewhere,
    /// Whether the scenario index holds what the `.feature` files say.
    pub(crate) index_current: bool,
}

/// What the records of every change say that a check of some of them asks.
#[derive(Debug, Default)]
pub(crate) struct Elsewhere {
    pub(crate) changes: BTreeSet<String>,
    pub(crate) subjects: BTreeSet<String>,
    /// The workflow versions a record of the ledger names.
    pub(crate) versions: BTreeSet<String>,
    /// The versions of the scale a change was judged by.
    pub(crate) scales: BTreeSet<String>,
    /// By its file, what a reference can name a record by: the id of a change, a scenario or a review; and the change of a
    /// settlement that is not of one of those judged.
    pub(crate) ids: HashMap<PathBuf, String>,
}

impl Judged {
    /// What a check of `changes` of `repo`, whose ledger is `ledger`, reads; `None` when the index cannot tell the records
    /// apart, and every record is then read. `ranged` are the changes a range asks its triggers of beside them.
    pub(crate) fn of(
        repo: &Path,
        ledger: &Path,
        changes: &[ChangeId],
        ranged: &[ChangeId],
    ) -> Option<Judged> {
        // what a test compares a picked read with; a release build does not look
        #[cfg(debug_assertions)]
        if std::env::var_os("CANON_TEST_WHOLE_READ").is_some() {
            return None;
        }
        let tier = GitTier::new(ledger);
        let archive = tier.archive_tier()?;
        let swept = Files::sweep(repo, &tier, &archive)?;
        let elsewhere = swept.elsewhere(repo, &tier, &archive);
        let picks = swept.picks(repo, changes, ranged, &elsewhere)?;
        let judged = swept.read(&tier, &archive, picks, elsewhere, repo)?;
        let named = &judged.elsewhere.versions;
        (!crate::workflow::commands::names_undefined(repo, named)).then_some(judged)
    }
}

/// Every file the check may ask about, with what the index says of it.
struct Files {
    features: Vec<Swept>,
    ledger: Vec<(RecordKind, Vec<Swept>)>,
    damage_alone: Vec<(RecordKind, Vec<Swept>)>,
    evidence: Vec<Swept>,
    /// What of the ledger's evidence cannot be listed.
    refused: Vec<EvidenceViolation>,
    archived_evidence: Vec<Swept>,
    /// Every other kind of the archive.
    archived: Vec<(RecordKind, Vec<Swept>)>,
}

impl Files {
    /// Sweeps the files and writes the index back; `None` when one kind cannot be listed or read.
    fn sweep(repo: &Path, tier: &GitTier, archive: &GitTier) -> Option<Files> {
        let mut index = Index::open(repo);
        let index = &mut index;
        let features = sweep_features(repo, index)?;
        let ledger = KINDS
            .into_iter()
            .map(|kind| {
                Some((
                    kind,
                    sweep_kind(index, tier, "ledger", kind, Bodies::Dropped)?,
                ))
            })
            .collect::<Option<_>>()?;
        let damage_alone = DAMAGE_ALONE
            .into_iter()
            .map(|kind| Some((kind, sweep_damage(index, tier, BESIDE, kind)?)))
            .collect::<Option<_>>()?;
        let (evidence, refused) = sweep_evidence(tier, index)?;
        let found = Files {
            features,
            ledger,
            damage_alone,
            evidence,
            refused,
            archived_evidence: sweep_archived_evidence(archive, index)?,
            archived: RecordKind::ALL
                .into_iter()
                .filter(|kind| *kind != RecordKind::Evidence)
                .map(|kind| Some((kind, sweep_archived(index, archive, kind)?)))
                .collect::<Option<_>>()?,
        };
        // every file of the two was swept: what is left stands for one that is gone
        for side in [ARCHIVE, BESIDE] {
            index.forget(&format!("{side}/"));
        }
        let mut all: Vec<&[Swept]> =
            vec![&found.features, &found.evidence, &found.archived_evidence];
        let kinds = found
            .ledger
            .iter()
            .chain(&found.damage_alone)
            .chain(&found.archived);
        all.extend(kinds.map(|(_, files)| files.as_slice()));
        std::mem::take(index).save(repo, &all);
        Some(found)
    }

    fn of_kind(&self, kind: RecordKind) -> &[Swept] {
        among_kinds(&self.ledger, kind)
    }

    fn archived_of(&self, kind: RecordKind) -> &[Swept] {
        among_kinds(&self.archived, kind)
    }

    fn keys(&self) -> impl Iterator<Item = (RecordKind, &Keys)> + Clone {
        self.ledger
            .iter()
            .flat_map(|(kind, files)| files.iter().filter_map(keys).map(move |keys| (*kind, keys)))
    }

    fn elsewhere(&self, repo: &Path, tier: &GitTier, archive: &GitTier) -> Elsewhere {
        let mut told = Elsewhere {
            changes: crate::pull_request::brief_slugs(repo).collect(),
            ..Elsewhere::default()
        };
        for (kind, keys) in self.keys() {
            match kind {
                RecordKind::Change => told.changes.extend(keys.change.iter().cloned()),
                RecordKind::Subject => told.subjects.extend(keys.subject.iter().cloned()),
                _ => {}
            }
            told.versions.extend(keys.versions.iter().cloned());
            told.scales.extend(keys.scale.iter().cloned());
        }
        for (kind, id) in [
            (
                RecordKind::Review,
                review_id as fn(&Swept) -> Option<&String>,
            ),
            (RecordKind::Change, change_id),
            (RecordKind::Scenario, scenario_id),
            (RecordKind::ScenarioState, scenario_id),
        ] {
            told.ids.extend(self.told(kind, tier, archive, id));
        }
        told
    }

    /// What `id` says of the records of `kind` on both sides, by their files.
    fn told<'a>(
        &'a self,
        kind: RecordKind,
        tier: &'a GitTier,
        archive: &'a GitTier,
        id: impl Fn(&Swept) -> Option<&String> + Copy + 'a,
    ) -> impl Iterator<Item = (PathBuf, String)> + 'a {
        [
            (tier.root(), self.of_kind(kind)),
            (archive.root(), self.archived_of(kind)),
        ]
        .into_iter()
        .flat_map(move |(root, files)| {
            let named = move |file: &Swept| Some((root.join(&file.path), id(file)?.clone()));
            files.iter().filter_map(named)
        })
    }

    /// The changes a record names and `known` does not hold. The gate keeps what is held against such a name, for whoever is
    /// judged.
    fn strays(&self, known: &BTreeSet<String>) -> Vec<ChangeId> {
        let named: BTreeSet<&String> = self
            .keys()
            .flat_map(|(kind, keys)| match kind {
                RecordKind::Subject => keys.changes.as_slice(),
                RecordKind::ChangeState | RecordKind::WorkflowEvent | RecordKind::Review => {
                    keys.change.as_slice()
                }
                _ => &[],
            })
            .filter(|id| !known.contains(*id))
            .collect();
        named
            .into_iter()
            .filter_map(|id| ChangeId::parse(id).ok())
            .collect()
    }

    /// The changes, subjects and scenarios the verdict on `changes` turns on.
    fn picks(
        &self,
        repo: &Path,
        changes: &[ChangeId],
        ranged: &[ChangeId],
        elsewhere: &Elsewhere,
    ) -> Option<Picks> {
        let mut changes = [changes, ranged].concat();
        changes.extend(self.strays(&elsewhere.changes));
        let features = tagged_in(repo, &self.features);
        let by_change = flows(repo, &[], &features).ok()?;
        // the scenario index may lag the `.feature` files, which say whose a scenario is
        let owned: Vec<Keys> = crate::inventory::scenario_owners(repo)
            .into_iter()
            .map(|(scenario, subject)| Keys {
                scenario: Some(scenario),
                subject,
                ..Keys::default()
            })
            .collect();
        let records = self
            .keys()
            .chain(owned.iter().map(|keys| (RecordKind::Scenario, keys)));
        let mut picks = Picks::default();
        picks.join(
            Start::Changes(&changes),
            Of::Subjects,
            records.clone(),
            &by_change,
            &features,
        );
        // a finding of any change that names a scenario of theirs holds it, and asks for a look
        let naming: Vec<String> = records
            .clone()
            .filter(|(kind, keys)| {
                *kind == RecordKind::Finding
                    && keys.scenarios.iter().any(|id| picks.scenarios.contains(id))
            })
            .filter_map(|(_, keys)| keys.change.clone())
            .collect();
        picks.changes.extend(naming);
        picks.widen_to_looks(records.clone());
        // evidence of a task of theirs can name a scenario of anyone, whose evidence then counts too
        let attested = self
            .evidence_facts()
            .flat_map(|(_, facts)| facts.lines())
            .filter_map(|line| {
                let (task, scenario) = line.subjects();
                let (change, _) = task?.split_once('#')?;
                scenario.filter(|_| picks.changes.contains(change))
            });
        picks.scenarios.extend(attested.map(str::to_string));
        picks.widen_to_surfaces(records.clone(), &features);
        picks.widen_to_handing(records);
        // whether a change shipped is read off every version of a subject that ever held it
        for file in self.archived_of(RecordKind::Subject) {
            if let Facts::Adoption(adoption) = &file.entry.facts {
                let held = |id: &String| changes.iter().any(|change| change.as_str() == id);
                if adoption.changes.iter().any(held) {
                    picks.history.extend(adoption.subjects.iter().cloned());
                }
            }
        }
        Some(picks)
    }

    fn evidence_facts(&self) -> impl Iterator<Item = (&Path, &FileFacts)> {
        self.evidence
            .iter()
            .filter_map(|file| match &file.entry.facts {
                Facts::Evidence(facts) => Some((file.path.as_path(), facts)),
                _ => None,
            })
    }

    fn read(
        self,
        tier: &GitTier,
        archive: &GitTier,
        mut picks: Picks,
        mut elsewhere: Elsewhere,
        repo: &Path,
    ) -> Option<Judged> {
        let index_current = index_current(repo, self.of_kind(RecordKind::Scenario), &self.features);
        let mut records = Snapshot::new(tier.root());

        let promoted = self
            .damage_alone
            .iter()
            .flat_map(|(_, files)| files.iter().filter_map(keys))
            .filter_map(|keys| keys.operation.clone())
            .collect();
        for (kind, files) in &self.damage_alone {
            let unreadable = files
                .iter()
                .filter_map(|file| keys(file)?.violation.clone());
            records.pass_ledger(*kind, unreadable.collect());
        }

        let refused_archived = listing(archive, RecordKind::Evidence)?.refused.clone();
        self.hold_evidence(tier, &picks, &mut records, &mut elsewhere, refused_archived)?;
        picks.reviewed.clone_from(&picks.scenarios);

        let findings = read_picked(
            tier,
            RecordKind::Finding,
            self.of_kind(RecordKind::Finding),
            |_, keys| picks.takes(RecordKind::Finding, keys),
        )?;
        let archived_findings = self.read_archived(archive, RecordKind::Finding, |file| {
            keys(file).is_some_and(|keys| picks.takes(RecordKind::Finding, keys))
        })?;
        // a finding written before 0.61 takes its stage from the review it names, whoever's that is
        let named: HashSet<&str> = findings
            .records
            .iter()
            .chain(&archived_findings.records)
            .filter(|raw| raw.0.get("stage").is_none())
            .filter_map(|raw| raw.0["review_id"].as_str())
            .collect();
        let takes_review = |keys: &Keys| {
            picks.takes(RecordKind::Review, keys)
                || keys
                    .review_id
                    .as_deref()
                    .is_some_and(|id| named.contains(id))
        };
        for (kind, files) in &self.ledger {
            let read = match kind {
                RecordKind::Finding => continue,
                RecordKind::Review => read_picked(tier, *kind, files, |_, keys| takes_review(keys)),
                // of no change
                RecordKind::StrategyItem | RecordKind::CiRun => {
                    read_picked(tier, *kind, files, |_, _| true)
                }
                _ => read_picked(tier, *kind, files, |_, keys| picks.takes(*kind, keys)),
            };
            records.hold_ledger(*kind, read?);
        }
        // the gate asks for the records of these alone, and of every kind for what does not read
        let of_a_subject = |file: &Swept| match &file.entry.facts {
            Facts::Adoption(adoption) => adoption
                .subjects
                .iter()
                .any(|subject| picks.subjects.contains(subject) || picks.history.contains(subject)),
            _ => false,
        };
        for (kind, _) in &self.archived {
            let read = match kind {
                RecordKind::Finding => continue,
                RecordKind::Review => {
                    self.read_archived(archive, *kind, |file| keys(file).is_some_and(takes_review))
                }
                RecordKind::ChangeState => self.read_archived(archive, *kind, |file| {
                    keys(file).is_some_and(|keys| picks.takes(*kind, keys))
                }),
                RecordKind::Subject => self.read_archived(archive, *kind, of_a_subject),
                _ => self.read_archived(archive, *kind, |_| false),
            };
            records.hold_archive(*kind, read?);
        }
        records.hold_ledger(RecordKind::Finding, findings);
        records.hold_archive(RecordKind::Finding, archived_findings);
        let settled = RecordKind::FindingSettlement;
        elsewhere
            .ids
            .extend(self.told(settled, tier, archive, |file| {
                let change = keys(file)?.change.as_ref()?;
                (!picks.changes.contains(change)).then_some(change)
            }));

        let mut adopted = HashMap::new();
        for kind in [RecordKind::Subject, RecordKind::Change] {
            note_adoptions(self.archived_of(kind), &mut adopted);
        }
        let archived = archived_facts(self.archived_evidence);
        records.set_outline(Arc::new(EvidenceOutline {
            ledger: ledger_facts(self.evidence),
            archive: LazyLock::new(Box::new(move || Some(archived))),
            adopted: LazyLock::new(Box::new(move || Some(adopted))),
        }));
        Some(Judged {
            records,
            promoted,
            elsewhere,
            index_current,
        })
    }

    /// The archived records of `kind` that `takes` picks, and why each that does not read does not.
    fn read_archived(
        &self,
        archive: &GitTier,
        kind: RecordKind,
        takes: impl Fn(&Swept) -> bool,
    ) -> Option<SharedRead> {
        let mut read = SharedRead::default();
        let mut picked = Vec::new();
        for file in self.archived_of(kind) {
            match violation(file) {
                Some(violation) => read.violations.push(violation.clone()),
                None if takes(file) => picked.push(file.path.as_path()),
                None => {}
            }
        }
        for loaded in archive.read_files(kind, &picked).ok()? {
            match loaded {
                Ok(raw) => read.records.push(raw),
                Err(violation) => read.violations.push(violation),
            }
        }
        Some(read)
    }

    /// Holds the evidence of `picks` in `records`, both sides of it.
    fn hold_evidence(
        &self,
        tier: &GitTier,
        picks: &Picks,
        records: &mut Snapshot,
        elsewhere: &mut Elsewhere,
        refused_archived: Vec<EvidenceViolation>,
    ) -> Option<()> {
        let ledger: Vec<(&Path, &FileFacts)> = self.evidence_facts().collect();
        let names = EvidenceNames {
            changes: picks.changes.clone(),
            scenarios: picks.scenarios.clone(),
        };
        let mut sides = tier
            .ledger_side(&ledger, &|task, scenario| names.takes(task, scenario))
            .ok()?;
        elsewhere.versions.append(&mut sides.workflows);
        let mut violations = self.refused.clone();
        violations.append(&mut sides.ledger.1);
        records.hold_evidence((sides.ledger.0, violations));
        records.keep_evidence_to(names, refused_archived);
        Some(())
    }
}

fn among_kinds(kinds: &[(RecordKind, Vec<Swept>)], kind: RecordKind) -> &[Swept] {
    kinds
        .iter()
        .find(|(of, _)| *of == kind)
        .map_or(&[], |(_, files)| files)
}

fn violation(file: &Swept) -> Option<&EvidenceViolation> {
    match &file.entry.facts {
        Facts::Record(keys) => keys.violation.as_ref(),
        Facts::Adoption(adoption) => adoption.violation.as_ref(),
        _ => None,
    }
}

fn review_id(file: &Swept) -> Option<&String> {
    keys(file)?.review_id.as_ref()
}

fn scenario_id(file: &Swept) -> Option<&String> {
    keys(file)?.scenario.as_ref()
}

/// The change the change record `file` is of.
fn change_id(file: &Swept) -> Option<&String> {
    match &file.entry.facts {
        Facts::Record(keys) => keys.change.as_ref(),
        Facts::Adoption(adoption) => adoption.changes.first(),
        _ => None,
    }
}

/// The records of `kind`, one file each, in the archive.
fn sweep_archived(index: &mut Index, archive: &GitTier, kind: RecordKind) -> Option<Vec<Swept>> {
    match kind {
        RecordKind::Subject | RecordKind::Change => {
            sweep_adoptions(archive, index, kind, Bodies::Dropped)
        }
        RecordKind::PreservationEvent => sweep_damage(index, archive, ARCHIVE, kind),
        _ => sweep_kind(index, archive, ARCHIVE, kind, Bodies::Dropped),
    }
}

/// The files of `kind` in `tier`, the `side` of the records, with why each that does not read does not and no more.
fn sweep_damage(
    index: &mut Index,
    tier: &GitTier,
    side: &str,
    kind: RecordKind,
) -> Option<Vec<Swept>> {
    let of = |violation: Option<EvidenceViolation>, operation: Option<String>| {
        Facts::Record(Keys {
            violation,
            operation,
            ..Keys::default()
        })
    };
    let listed = listing(tier, kind)?;
    index.sweep(side, tier.root(), &listed.files, |paths| {
        if kind != RecordKind::PreservationEvent {
            let read = tier
                .each_of_files(kind, paths, |read| read.map(drop).err())
                .ok()?;
            return Some(read.into_iter().map(|why| of(why, None)).collect());
        }
        // they can be the largest records there are: a sound one is told by its bytes, and no body is built
        paths
            .iter()
            .map(|path| {
                Some(match tier.preservation_event(path).ok()? {
                    Ok(Ok(event)) => of(None, Some(event.operation_id)),
                    Ok(Err(e)) => {
                        let why = format!("{} row does not deserialize: {e}", kind.as_str());
                        let class = FailureClass::Malformed;
                        of(
                            Some(EvidenceViolation::new(class, kind.as_str(), why)),
                            None,
                        )
                    }
                    Err(violation) => of(Some(violation), None),
                })
            })
            .collect()
    })
}
