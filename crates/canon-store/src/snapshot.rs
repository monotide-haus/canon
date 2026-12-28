//! One reading of a repository's committed records: the ledger and the archive beside it, each record kind
//! scanned at most once.
//!
//! A scan walks a kind's directory, stats every file and validates what changed. A command that asks many
//! questions of the same records (the next steps after a write ask per subject and per change) takes one
//! [`Snapshot`] and passes it down, so the cost of a kind is one scan whatever the number of questions.
//!
//! # Which state it shows
//! A kind is read when it is first asked for and is then fixed: a record written later is not in it. There is no
//! invalidation, on purpose. Code that must see a write takes a new snapshot after it, as the next steps of a
//! write command do. A snapshot therefore belongs to one step of one command and is never a global: a process
//! that outlives one state of the disk (`canon dashboard`, `ingest-records --watch`) takes one per request or pass.
//!
//! # Failure
//! A scan that fails is not kept: the caller gets the error, and the next question scans again.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use canon_model::envelope::RecordKind;
use canon_model::evidence::{EvidenceViolation, RawRecord};

use crate::evidence_files::{LedgerEvidence, ScenarioLines};
use crate::git_tier::{GitTier, RecordNames, SharedRead, SharedScanResult};
use crate::outline::EvidenceNames;
use crate::tier::{StoreError, TierQuery};

const KINDS: usize = RecordKind::ALL.len();

/// The kinds of one tier root, each read on first use.
#[derive(Debug, Clone)]
struct Side {
    tier: GitTier,
    kinds: [OnceLock<SharedRead>; KINDS],
    /// Of a kind that was passed through without keeping it ([`Snapshot::archive_each`], [`Snapshot::ledger_unreadable`]):
    /// the files that did not read.
    passed: [OnceLock<Vec<EvidenceViolation>>; KINDS],
    /// Of a kind whose read keeps to some records ([`Snapshot::keep_archive_to`]): their files.
    kept: [Option<RecordNames>; KINDS],
}

impl Side {
    fn new(tier: GitTier) -> Self {
        Self {
            tier,
            kinds: std::array::from_fn(|_| OnceLock::new()),
            passed: std::array::from_fn(|_| OnceLock::new()),
            kept: std::array::from_fn(|_| None),
        }
    }

    /// Where `kind` sits in the arrays.
    fn at(kind: RecordKind) -> usize {
        RecordKind::ALL
            .iter()
            .position(|known| *known == kind)
            .expect("`RecordKind::ALL` lists every kind")
    }

    fn read(&self, kind: RecordKind) -> Result<&SharedRead, StoreError> {
        let at = Self::at(kind);
        let slot = &self.kinds[at];
        if let Some(read) = slot.get() {
            return Ok(read);
        }
        let read = match &self.kept[at] {
            Some(names) => names.read(|_| true)?,
            None => self.tier.read_shared(&TierQuery::kind(kind))?,
        };
        Ok(slot.get_or_init(|| read))
    }
}

/// The ledger and the archive of one repository, as they stood when each kind was first asked for (module doc).
#[derive(Debug, Clone)]
pub struct Snapshot {
    ledger: Side,
    archive: Option<Side>,
    /// The ledger's evidence files as read, and what of them does not read. The archive's side of evidence is what these leave
    /// over, so both sides stand on one listing.
    evidence: OnceLock<(Arc<LedgerEvidence>, Vec<EvidenceViolation>)>,
    /// The ledger's evidence a caller holds in place of a scan ([`Self::hold_evidence`]).
    located: Option<SharedScanResult>,
    /// Whose evidence the archive's side is kept to ([`Self::keep_evidence_to`]).
    names: Option<Arc<(EvidenceNames, Vec<EvidenceViolation>)>>,
}

impl Snapshot {
    /// The records under `ledger_root`. Nothing is read yet.
    pub fn new(ledger_root: &Path) -> Self {
        Self::of(GitTier::new(ledger_root))
    }

    /// The records of the ledger `tier` and of the archive beside it. Nothing is read yet.
    pub fn of(tier: GitTier) -> Self {
        Self {
            archive: tier.archive_tier().map(Side::new),
            ledger: Side::new(tier),
            evidence: OnceLock::new(),
            located: None,
            names: None,
        }
    }

    /// Makes `read` what [`Self::ledger`] answers for `kind`, in place of a scan: for a caller that knows which records its
    /// questions turn on, and holds those and every file that does not read.
    pub fn hold_ledger(&mut self, kind: RecordKind, read: SharedRead) {
        self.ledger.kinds[Side::at(kind)] = OnceLock::from(read);
    }

    /// [`Self::hold_ledger`] for the archive's side of `kind`.
    pub fn hold_archive(&mut self, kind: RecordKind, read: SharedRead) {
        if let Some(side) = &mut self.archive {
            side.kinds[Side::at(kind)] = OnceLock::from(read);
        }
    }

    /// [`Self::hold_ledger`] for evidence, each record with the file it stands in.
    pub fn hold_evidence(&mut self, located: SharedScanResult) {
        let read = SharedRead {
            records: located.0.iter().map(|(_, raw)| Arc::clone(raw)).collect(),
            violations: located.1.clone(),
        };
        self.hold_ledger(RecordKind::Evidence, read);
        self.located = Some(located);
    }

    /// Makes the archive's side of evidence answer with the records of `names` alone and with everything there that does not read,
    /// opened when first asked for. The outline ([`Self::set_outline`]) says which files those are; `refused` are the entries of
    /// the archive that are no evidence file.
    pub fn keep_evidence_to(&mut self, names: EvidenceNames, refused: Vec<EvidenceViolation>) {
        self.names = Some(Arc::new((names, refused)));
    }

    /// Makes `unreadable` what [`Self::ledger_unreadable`] answers for `kind`: for a caller that knows which files do not read
    /// and asks for no record of the kind.
    pub fn pass_ledger(&mut self, kind: RecordKind, unreadable: Vec<EvidenceViolation>) {
        self.ledger.passed[Side::at(kind)] = OnceLock::from(unreadable);
    }

    /// Makes [`Self::archive`] answer for `kind` with the records of the files in `names` alone, opened when first asked
    /// for: for a caller that can tell by their names which archived records its questions turn on. Evidence has no such
    /// names.
    pub fn keep_archive_to(&mut self, kind: RecordKind, names: RecordNames) {
        if let Some(side) = &mut self.archive {
            side.kept[Side::at(kind)] = Some(names);
        }
    }

    /// Tells the ledger tier what is known of the record files ([`crate::outline`]).
    pub fn set_outline(&mut self, outline: Arc<crate::outline::EvidenceOutline>) {
        self.ledger.tier.set_outline(outline);
    }

    /// The ledger tier itself, for what is not a read of a record kind.
    pub fn ledger_tier(&self) -> &GitTier {
        &self.ledger.tier
    }

    /// The archive tier itself; `None` when the ledger root has no archive beside it
    /// ([`crate::archive::archive_root_of`]).
    pub fn archive_tier(&self) -> Option<&GitTier> {
        self.archive.as_ref().map(|side| &side.tier)
    }

    /// Every record of `kind` the ledger holds, and the files that do not read, as
    /// [`crate::tier::Tier::read`] returns them.
    pub fn ledger(&self, kind: RecordKind) -> Result<&SharedRead, StoreError> {
        if !self.is_divided(kind) {
            return self.ledger.read(kind);
        }
        let slot = &self.ledger.kinds[Side::at(kind)];
        if let Some(read) = slot.get() {
            return Ok(read);
        }
        let (evidence, violations) = self.evidence()?;
        let read = SharedRead {
            records: evidence.located().map(|(_, raw)| raw).collect(),
            violations: violations.clone(),
        };
        Ok(slot.get_or_init(|| read))
    }

    /// The records [`Self::ledger`] gives of evidence, each with the file it stands in.
    pub fn ledger_evidence_located(&self) -> Result<SharedScanResult, StoreError> {
        if let Some(located) = &self.located {
            return Ok(located.clone());
        }
        if !self.is_divided(RecordKind::Evidence) {
            return self.ledger.tier.read_located(RecordKind::Evidence);
        }
        let (evidence, violations) = self.evidence()?;
        Ok((evidence.located().collect(), violations.clone()))
    }

    /// The files of `kind` in the ledger that do not read. Of a kind this snapshot does not hold, each file is read, judged and
    /// dropped, so a caller that wants no record of a large kind holds none.
    pub fn ledger_unreadable(&self, kind: RecordKind) -> Result<&[EvidenceViolation], StoreError> {
        let at = Side::at(kind);
        if let Some(read) = self.ledger.kinds[at].get() {
            return Ok(&read.violations);
        }
        if self.is_divided(kind) {
            return Ok(&self.evidence()?.1);
        }
        let passed = &self.ledger.passed[at];
        if let Some(unreadable) = passed.get() {
            return Ok(unreadable);
        }
        let unreadable = self.ledger.tier.unreadable_of(kind)?;
        Ok(passed.get_or_init(|| unreadable))
    }

    /// Whether a file of `kind` can hold records of both sides: evidence beside an archive.
    fn is_divided(&self, kind: RecordKind) -> bool {
        self.archive.is_some() && self.ledger.tier.keeps_lines(kind)
    }

    fn evidence(&self) -> Result<&(Arc<LedgerEvidence>, Vec<EvidenceViolation>), StoreError> {
        if let Some(read) = self.evidence.get() {
            return Ok(read);
        }
        let read = self.ledger.tier.ledger_evidence_checked()?;
        Ok(self.evidence.get_or_init(|| read))
    }

    /// The archive's side of `kind`; `None` without an archive.
    pub fn archive(&self, kind: RecordKind) -> Result<Option<&SharedRead>, StoreError> {
        let Some(side) = &self.archive else {
            return Ok(None);
        };
        if !self.is_divided(kind) {
            return side.read(kind).map(Some);
        }
        let slot = &side.kinds[Side::at(kind)];
        if let Some(read) = slot.get() {
            return Ok(Some(read));
        }
        let mut records = Vec::new();
        let violations = self.pass(side, kind, |record| records.push(Arc::new(record)))?;
        let read = SharedRead {
            records,
            violations,
        };
        Ok(Some(slot.get_or_init(|| read)))
    }

    /// Hands every record of `kind` in the archive `side` to `each` and returns what does not read.
    fn pass(
        &self,
        side: &Side,
        kind: RecordKind,
        mut each: impl FnMut(RawRecord),
    ) -> Result<Vec<EvidenceViolation>, StoreError> {
        if self.is_divided(kind) {
            if let Some((names, refused)) = self.names.as_deref() {
                let tier = &self.ledger.tier;
                if let Some(unread) = tier.archived_by_outline(names, &mut each)? {
                    return Ok(refused.iter().cloned().chain(unread).collect());
                }
            }
            let (ledger, _) = self.evidence()?;
            side.tier
                .archived_evidence_beside(Some(ledger), None, &mut |_, record| each(record))
        } else {
            side.tier.visit(&TierQuery::kind(kind), each)
        }
    }

    /// Where the archived evidence names each scenario; `None` without an archive.
    pub fn archived_scenario_lines(&self) -> Result<Option<ScenarioLines>, StoreError> {
        let Some(archive) = &self.archive else {
            return Ok(None);
        };
        let (ledger, _) = self.evidence()?;
        ScenarioLines::of(Some(ledger), archive.tier.evidence_files()?).map(Some)
    }

    /// Hands every record of `kind` the archive holds to `each` and keeps none, so what the caller makes of it is the only
    /// form held. A kind this snapshot already holds is handed over from that read. The files that do not read are kept for
    /// [`Self::archive_unreadable`], so the two open no file twice. Nothing is handed over without an archive.
    pub fn archive_each(
        &self,
        kind: RecordKind,
        mut each: impl FnMut(&RawRecord),
    ) -> Result<(), StoreError> {
        let Some(side) = &self.archive else {
            return Ok(());
        };
        let at = Side::at(kind);
        if let Some(read) = side.kinds[at].get() {
            for record in &read.records {
                each(record);
            }
        } else {
            let unreadable = self.pass(side, kind, |record| each(&record))?;
            side.passed[at].get_or_init(|| unreadable);
        }
        Ok(())
    }

    /// Every file of the archive that does not read, over the kinds canon knows, in [`RecordKind::ALL`] order. A kind this
    /// snapshot holds, or passed through [`Self::archive_each`], is answered from that read; another is walked and judged,
    /// and none of its bodies is kept: the archive is most of a repository's record files. A later read of such a kind
    /// walks it again, so a caller that reads history asks this after. A directory that cannot be listed, a symlink or an
    /// unreadable file is the error.
    pub fn archive_unreadable(&self) -> Result<Vec<EvidenceViolation>, StoreError> {
        let mut found = Vec::new();
        let Some(archive) = &self.archive else {
            return Ok(found);
        };
        for ((kind, slot), passed) in RecordKind::ALL
            .into_iter()
            .zip(&archive.kinds)
            .zip(&archive.passed)
        {
            match (slot.get(), passed.get()) {
                (Some(read), _) => found.extend_from_slice(&read.violations),
                (None, Some(unreadable)) => found.extend_from_slice(unreadable),
                (None, None) if self.is_divided(kind) => {
                    found.extend(self.pass(archive, kind, |_| {})?);
                }
                (None, None) => found.extend(archive.tier.unreadable_of(kind)?),
            }
        }
        Ok(found)
    }

    /// Every version of `kind`, the ledger's side then the archive's: [`GitTier::read_history`] without the copy.
    pub fn history(
        &self,
        kind: RecordKind,
    ) -> Result<impl Iterator<Item = &SharedRead>, StoreError> {
        let ledger = self.ledger(kind)?;
        Ok(std::iter::once(ledger).chain(self.archive(kind)?))
    }
}

#[cfg(test)]
mod tests {
    use canon_model::{Actor, Change, ChangeId, ChangeStatus, Envelope};

    use super::*;
    use crate::tier::Tier as _;

    fn change(id: &str) -> Change {
        Change::new(
            Envelope::current(
                RecordKind::Change,
                chrono::Utc::now(),
                Actor::new_unattributed("t"),
            ),
            ChangeId::parse(id).unwrap(),
            "S2",
            "draft",
            ChangeStatus::Proposed,
        )
    }

    fn walks_of(root: &Path) -> usize {
        crate::git_tier::scans_on_this_thread()
            .get(&root.join("kind=change"))
            .copied()
            .unwrap_or(0)
    }

    /// A snapshot answers every question about a kind from one walk and never shows a later write; the snapshot a caller takes
    /// after its write does.
    #[test]
    fn a_kind_is_walked_once_and_a_later_write_needs_a_new_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join(".canon/ledger");
        let tier = GitTier::new(&ledger);
        tier.write(&change("first")).unwrap();

        let before = walks_of(&ledger);
        let records = Snapshot::new(&ledger);
        assert_eq!(walks_of(&ledger), before, "nothing is read yet");
        assert_eq!(records.ledger(RecordKind::Change).unwrap().records.len(), 1);
        tier.write(&change("second")).unwrap();
        let after_write = walks_of(&ledger);
        assert_eq!(records.ledger(RecordKind::Change).unwrap().records.len(), 1);
        assert_eq!(
            walks_of(&ledger),
            after_write,
            "the second question walks nothing"
        );

        let next = Snapshot::new(&ledger);
        assert_eq!(next.ledger(RecordKind::Change).unwrap().records.len(), 2);
    }
}
