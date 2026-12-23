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
use std::sync::OnceLock;

use canon_model::envelope::RecordKind;
use canon_model::evidence::{EvidenceViolation, RawRecord};

use crate::git_tier::{GitTier, SharedRead};
use crate::tier::{StoreError, TierQuery};

const KINDS: usize = RecordKind::ALL.len();

/// The kinds of one tier root, each read on first use.
#[derive(Debug)]
struct Side {
    tier: GitTier,
    kinds: [OnceLock<SharedRead>; KINDS],
    /// Of a kind [`Snapshot::archive_each`] passed through without keeping it: the files that did not read.
    passed: [OnceLock<Vec<EvidenceViolation>>; KINDS],
}

impl Side {
    fn new(tier: GitTier) -> Self {
        Self {
            tier,
            kinds: std::array::from_fn(|_| OnceLock::new()),
            passed: std::array::from_fn(|_| OnceLock::new()),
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
        let slot = &self.kinds[Self::at(kind)];
        if let Some(read) = slot.get() {
            return Ok(read);
        }
        let read = self.tier.read_shared(&TierQuery::kind(kind))?;
        Ok(slot.get_or_init(|| read))
    }
}

/// The ledger and the archive of one repository, as they stood when each kind was first asked for (module doc).
#[derive(Debug)]
pub struct Snapshot {
    ledger: Side,
    archive: Option<Side>,
}

impl Snapshot {
    /// The records under `ledger_root`. Nothing is read yet.
    pub fn new(ledger_root: &Path) -> Self {
        let tier = GitTier::new(ledger_root);
        Self {
            archive: tier.archive_tier().map(Side::new),
            ledger: Side::new(tier),
        }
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
        self.ledger.read(kind)
    }

    /// The archive's side of `kind`; `None` without an archive.
    pub fn archive(&self, kind: RecordKind) -> Result<Option<&SharedRead>, StoreError> {
        self.archive
            .as_ref()
            .map(|side| side.read(kind))
            .transpose()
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
            let unreadable = side
                .tier
                .visit(&TierQuery::kind(kind), |record| each(&record))?;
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
