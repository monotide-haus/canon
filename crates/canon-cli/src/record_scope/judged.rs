//! What the check of a pull request reads (`canon gate check --pull-request`): the records its verdict on the linked changes
//! turns on, and every file that does not read, whoever's it is.
//!
//! # What is opened
//! The records of the linked changes and of every change of their subjects, of the scenarios those own or a `@flow:` tag
//! gives them, and what no file name or line gives to anyone. The archive's records are picked by the same measure. The rest
//! is known by the index alone.
//!
//! # What of the rest still counts
//! Whoever's they are, a pull request is held by the ledger's files that do not read and are not named as another change's, a
//! review or finding not named as its content computes, archived evidence that does not read, and a version of a workflow
//! or of the scale nobody can find. The index keeps no file that does not read, so each of those is opened by every call, and
//! [`Elsewhere`] tells what the others name.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use canon_model::{ChangeId, EvidenceViolation, FailureClass, RecordKind, ScenarioId};
use canon_store::evidence_files::FileFacts;
use canon_store::git_tier::{GitTier, SharedRead};
use canon_store::outline::{ArchivedFacts, EvidenceOutline};
use canon_store::snapshot::Snapshot;

use super::{
    archived_facts, flows, index_current, keys, ledger_facts, note_adoptions, read_picked,
    sweep_adoptions, sweep_archived_evidence, sweep_evidence, sweep_features, sweep_kind,
    tagged_in, Adoption, Facts, Keys, Of, Picks, Start, KINDS,
};
use crate::record_index::{listing, Index, Swept, ARCHIVE, BESIDE};

/// The kinds of the ledger that are read for damage alone; only this check does, so the index names them apart.
const DAMAGE_ALONE: [RecordKind; 4] = [
    RecordKind::PreservationEvent,
    RecordKind::WorkEvent,
    RecordKind::ItemEvent,
    RecordKind::DirectiveEvent,
];

/// The archived kinds the index keeps nothing of: which of their records count is told by their names.
const NAMED_ALONE: [RecordKind; 2] = [RecordKind::Scenario, RecordKind::Divergence];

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
    /// By its file, what a reference can name a record by: the id of a change, a scenario or a review.
    pub(crate) ids: HashMap<PathBuf, String>,
}

impl Judged {
    /// What a check of `changes` of `repo`, whose ledger is `ledger`, reads; `None` when the index cannot tell the records
    /// apart, and every record is then read. `brought` are the archive's files, by their path below it, that the judged range
    /// changed: each is read, whoever's it is.
    pub(crate) fn of(
        repo: &Path,
        ledger: &Path,
        changes: &[ChangeId],
        brought: &BTreeSet<String>,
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
        let picks = swept.picks(repo, changes)?;
        swept.read(&tier, &archive, picks, elsewhere, brought, repo)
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
    archived_reviews: Vec<Swept>,
    archived_findings: Vec<Swept>,
    archived_subjects: Vec<Swept>,
    archived_changes: Vec<Swept>,
}

impl Files {
    /// Sweeps the files and writes the index back; `None` when one kind cannot be listed or read.
    fn sweep(repo: &Path, tier: &GitTier, archive: &GitTier) -> Option<Files> {
        let mut index = Index::open(repo);
        let index = &mut index;
        let features = sweep_features(repo, index)?;
        let ledger = KINDS
            .into_iter()
            .map(|kind| Some((kind, sweep_kind(index, tier, "ledger", kind)?)))
            .collect::<Option<_>>()?;
        let damage_alone = DAMAGE_ALONE
            .into_iter()
            .map(|kind| Some((kind, sweep_damage(index, tier, kind)?)))
            .collect::<Option<_>>()?;
        let (evidence, refused) = sweep_evidence(tier, index)?;
        let found = Files {
            features,
            ledger,
            damage_alone,
            evidence,
            refused,
            archived_evidence: sweep_archived_evidence(archive, index)?,
            archived_reviews: sweep_kind(index, archive, ARCHIVE, RecordKind::Review)?,
            archived_findings: sweep_kind(index, archive, ARCHIVE, RecordKind::Finding)?,
            archived_subjects: sweep_adoptions(archive, index, RecordKind::Subject)?,
            archived_changes: sweep_adoptions(archive, index, RecordKind::Change)?,
        };
        // every file of the two was swept: what is left stands for one that is gone
        for side in [ARCHIVE, BESIDE] {
            index.forget(&format!("{side}/"));
        }
        let mut all: Vec<&[Swept]> = vec![
            &found.features,
            &found.evidence,
            &found.archived_evidence,
            &found.archived_reviews,
            &found.archived_findings,
            &found.archived_subjects,
            &found.archived_changes,
        ];
        let kinds = found.ledger.iter().chain(&found.damage_alone);
        all.extend(kinds.map(|(_, files)| files.as_slice()));
        std::mem::take(index).save(repo, &all);
        Some(found)
    }

    fn of_kind(&self, kind: RecordKind) -> &[Swept] {
        self.ledger
            .iter()
            .find(|(of, _)| *of == kind)
            .map_or(&[], |(_, files)| files)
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
        let ids = |root: &Path, files: &[Swept], id: fn(&Keys) -> Option<&String>| {
            let named = |file: &Swept| Some((root.join(&file.path), id(keys(file)?)?.clone()));
            files.iter().filter_map(named).collect::<Vec<_>>()
        };
        for (kind, id) in [
            (
                RecordKind::Review,
                review_id as fn(&Keys) -> Option<&String>,
            ),
            (RecordKind::Change, |keys| keys.change.as_ref()),
            (RecordKind::Scenario, |keys| keys.scenario.as_ref()),
            (RecordKind::ScenarioState, |keys| keys.scenario.as_ref()),
        ] {
            told.ids.extend(ids(tier.root(), self.of_kind(kind), id));
        }
        told.ids
            .extend(ids(archive.root(), &self.archived_reviews, review_id));
        told
    }

    /// The changes, subjects and scenarios the verdict on `changes` turns on.
    fn picks(&self, repo: &Path, changes: &[ChangeId]) -> Option<Picks> {
        let features = tagged_in(repo, &self.features);
        let by_change = flows(repo, &[], &features).ok()?;
        // the scenario index may lag the `.feature` files, which say whose a scenario is
        let owned: Vec<Keys> = crate::inventory::scenario_owners(repo)
            .into_iter()
            .map(|(scenario, subject)| Keys {
                scenario: Some(scenario),
                subject: Some(subject),
                ..Keys::default()
            })
            .collect();
        let records = self
            .keys()
            .chain(owned.iter().map(|keys| (RecordKind::Scenario, keys)));
        let mut picks = Picks::default();
        picks.join(
            Start::Changes(changes),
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
        picks.widen_to_looks(records);
        // whether a change shipped is read off every version of a subject that ever held it
        for file in &self.archived_subjects {
            if let Facts::Adoption(Adoption {
                subjects,
                changes: listed,
                ..
            }) = &file.entry.facts
            {
                if listed
                    .iter()
                    .any(|id| changes.iter().any(|c| c.as_str() == id))
                {
                    picks.history.extend(subjects.iter().cloned());
                }
            }
        }
        Some(picks)
    }

    fn read(
        self,
        tier: &GitTier,
        archive: &GitTier,
        mut picks: Picks,
        mut elsewhere: Elsewhere,
        brought: &BTreeSet<String>,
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
        self.hold_evidence(
            tier,
            &mut picks,
            &mut records,
            &mut elsewhere,
            refused_archived,
        )?;
        picks.reviewed.clone_from(&picks.scenarios);

        let ours = |part: &str| {
            [
                &picks.changes,
                &picks.scenarios,
                &picks.subjects,
                &picks.history,
            ]
            .iter()
            .any(|of| of.contains(part))
        };
        let known =
            |part: &str| elsewhere.changes.contains(part) || elsewhere.subjects.contains(part);
        let brought_in = |path: &Path| brought.contains(&shown(path));
        let by_name = |path: &Path| {
            brought_in(path)
                || !crate::pull_request::names_another(&path.display().to_string(), &ours, &known)
        };

        let findings = read_picked(
            tier,
            RecordKind::Finding,
            self.of_kind(RecordKind::Finding),
            |_, keys| picks.takes(RecordKind::Finding, keys),
        )?;
        let archived = &self.archived_findings;
        let archived_findings = read_picked(archive, RecordKind::Finding, archived, |at, keys| {
            picks.takes(RecordKind::Finding, keys) || brought_in(&archived[at].path)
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
        let archived = &self.archived_reviews;
        let archived_reviews = read_picked(archive, RecordKind::Review, archived, |at, keys| {
            takes_review(keys) || brought_in(&archived[at].path)
        })?;
        for (kind, files) in &self.ledger {
            let read = match kind {
                RecordKind::Finding => continue,
                RecordKind::Review => read_picked(tier, *kind, files, |_, keys| takes_review(keys)),
                // of no change
                RecordKind::StrategyItem => read_picked(tier, *kind, files, |_, _| true),
                _ => read_picked(tier, *kind, files, |_, keys| picks.takes(*kind, keys)),
            };
            records.hold_ledger(*kind, read?);
        }
        records.hold_ledger(RecordKind::Finding, findings);
        records.hold_archive(RecordKind::Finding, archived_findings);
        records.hold_archive(RecordKind::Review, archived_reviews);

        for (kind, files) in [
            (RecordKind::Subject, &self.archived_subjects),
            (RecordKind::Change, &self.archived_changes),
        ] {
            let paths = files.iter().map(|file| file.path.as_path());
            let read = read_named(archive, kind, paths.filter(|path| by_name(path)))?;
            records.hold_archive(kind, read);
        }
        for kind in NAMED_ALONE {
            let listed = listing(archive, kind)?;
            let paths = listed.files.iter().map(|file| file.relative.as_path());
            let read = read_named(archive, kind, paths.filter(|path| by_name(path)))?;
            records.hold_archive(kind, read);
        }

        let mut adopted = HashMap::new();
        note_adoptions(&self.archived_subjects, &mut adopted);
        note_adoptions(&self.archived_changes, &mut adopted);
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

    /// Holds the evidence of `picks` in `records`, both sides of it, and adds the scenarios it names.
    fn hold_evidence(
        &self,
        tier: &GitTier,
        picks: &mut Picks,
        records: &mut Snapshot,
        elsewhere: &mut Elsewhere,
        refused_archived: Vec<EvidenceViolation>,
    ) -> Option<()> {
        let ledger: Vec<(&Path, &FileFacts)> = self
            .evidence
            .iter()
            .filter_map(|file| match &file.entry.facts {
                Facts::Evidence(facts) => Some((file.path.as_path(), facts)),
                _ => None,
            })
            .collect();
        let archived: Vec<(&Path, &ArchivedFacts)> = self
            .archived_evidence
            .iter()
            .filter_map(|file| match &file.entry.facts {
                Facts::Archived(facts) => Some((file.path.as_path(), facts)),
                _ => None,
            })
            .collect();
        let mut sides = tier
            .evidence_sides(&ledger, &archived, &|task, scenario| {
                takes_evidence(picks, task, scenario)
            })
            .ok()?;
        elsewhere.versions.append(&mut sides.workflows);
        picks.scenarios.extend(
            sides
                .ledger
                .0
                .iter()
                .filter_map(|(_, raw)| raw.0["scenario_id"].as_str().map(str::to_string)),
        );
        let mut violations = self.refused.clone();
        violations.append(&mut sides.ledger.1);
        records.hold_evidence((sides.ledger.0, violations));
        sides.archive.violations.splice(0..0, refused_archived);
        records.hold_archive(RecordKind::Evidence, sides.archive);
        Some(())
    }
}

fn review_id(keys: &Keys) -> Option<&String> {
    keys.review_id.as_ref()
}

/// Whether a line of evidence naming `task` and `scenario` is of `picks`, or of nobody that can be told.
fn takes_evidence(picks: &Picks, task: Option<&str>, scenario: Option<&str>) -> bool {
    let change = task.and_then(|task| task.split_once('#')).map(|(id, _)| id);
    let told = change.is_some() || scenario.is_some_and(|id| ScenarioId::parse(id).is_ok());
    !told
        || change.is_some_and(|id| picks.changes.contains(id))
        || scenario.is_some_and(|id| picks.scenarios.contains(id))
}

/// `path` below its tier as a range of git names it.
fn shown(path: &Path) -> String {
    let parts = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy());
    parts.collect::<Vec<_>>().join("/")
}

/// The files of `kind`, one of [`DAMAGE_ALONE`], with why each that does not read does not.
fn sweep_damage(index: &mut Index, tier: &GitTier, kind: RecordKind) -> Option<Vec<Swept>> {
    let of = |violation: Option<EvidenceViolation>, operation: Option<String>| {
        Facts::Record(Keys {
            violation,
            operation,
            ..Keys::default()
        })
    };
    let listed = listing(tier, kind)?;
    index.sweep(BESIDE, tier.root(), &listed.files, |paths| {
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

/// The records of `kind` at `paths` below `tier`, as a scan reads them.
fn read_named<'p>(
    tier: &GitTier,
    kind: RecordKind,
    paths: impl Iterator<Item = &'p Path>,
) -> Option<SharedRead> {
    let paths: Vec<&Path> = paths.collect();
    let mut read = SharedRead::default();
    for loaded in tier.read_files(kind, &paths).ok()? {
        match loaded {
            Ok(raw) => read.records.push(raw),
            Err(violation) => read.violations.push(violation),
        }
    }
    Some(read)
}
