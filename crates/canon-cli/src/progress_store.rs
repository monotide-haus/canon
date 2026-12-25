//! Where the `task` and `run` records are kept, shown (0.30 `record-links`).
//!
//! They live in `.canon/progress.db`, a sqlite file of the work tree the command ran in. A second worktree of
//! one repository has its own file, which is right for what the file holds in a checkout (the scenario
//! index is built from that worktree's `.feature` files); sharing one store between worktrees is a
//! separate change. `canon init-check` and every command that writes these records
//! ([`ProgressStore::line`]) print where it is.

use std::path::Path;

use canon_model::RecordKind;
use canon_store::sqlite_tier::SqliteTier;
use canon_store::storage::{placement, Placement, PROGRESS_DB};
use canon_store::tier::{Tier, TierQuery};

/// The sqlite file that holds the records a work tree keeps out of git.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgressStore;

impl ProgressStore {
    /// The progress store a write of `kinds` goes to: `Some` when at least one of `kinds` lives in it.
    pub fn written_by(kinds: &[RecordKind]) -> Option<Self> {
        kinds
            .iter()
            .any(|kind| placement(*kind) == Placement::Progress)
            .then_some(Self)
    }

    /// Where the records are: the file, relative to the repository.
    pub fn location(&self) -> String {
        PROGRESS_DB.to_string()
    }

    /// What kind of store it is and who shares it.
    pub fn note(&self) -> &'static str {
        "sqlite file of this worktree; another worktree of the repository has its own"
    }

    /// What a command that wrote progress records says, in one line.
    pub fn line(&self) -> String {
        format!("progress store: {} ({})", self.location(), self.note())
    }

    /// Open the file the way a reader does, without creating it: `Err` names the file and why it will not open.
    pub fn check(&self, repo: &Path) -> Result<(), String> {
        // The open alone does not read the file: a query that matches nothing (`since` in the future) does.
        let tier = SqliteTier::connect_read_only(&repo.join(PROGRESS_DB))
            .map_err(|e| format!("cannot open {PROGRESS_DB}: {e}"))?;
        let query =
            TierQuery::kind(RecordKind::Task).since(chrono::Utc::now() + chrono::Duration::days(1));
        tier.read(&query)
            .map(drop)
            .map_err(|e| format!("cannot open {PROGRESS_DB}: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_progress_store_is_the_canon_progress_db_file() {
        assert_eq!(ProgressStore.location(), ".canon/progress.db");
    }

    #[test]
    fn only_a_write_of_a_progress_kind_has_a_progress_store() {
        assert_eq!(
            ProgressStore::written_by(&[RecordKind::Task]),
            Some(ProgressStore)
        );
        assert_eq!(
            ProgressStore::written_by(&[RecordKind::Change, RecordKind::Subject]),
            None
        );
    }
}
