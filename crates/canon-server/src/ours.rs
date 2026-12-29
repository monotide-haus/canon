//! Which moves of the records are writes of this process ([`Ours`]). Of those a run of canon said what they are about; of any other
//! nobody did: another process wrote on the same folder, or the git host had other records.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::run::Repository;

#[derive(Debug, Default)]
pub(crate) struct Ours(Mutex<HashMap<Repository, Last>>);

/// The last move of the records of one repository. Until the ref follows they are still where they were before it; once they
/// were seen at its end, `before` is that end too, and whoever puts them back is another.
#[derive(Debug, Clone, Default)]
struct Last {
    before: String,
    to: String,
    /// How many moves there were that no write of this process made.
    others: u64,
}

impl Ours {
    fn held(&self) -> MutexGuard<'_, HashMap<Repository, Last>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A write is about to move the records of `repository` from `tip` to `to`.
    pub(crate) fn writes(&self, repository: &Repository, tip: &str, to: &str) {
        let mut held = self.held();
        let last = held.entry(repository.clone()).or_default();
        if last.to != tip {
            last.others += 1;
        }
        (last.before, last.to) = (tip.to_string(), to.to_string());
    }

    /// The records of `repository` are about to be put on `to`, which no write made.
    pub(crate) fn takes(&self, repository: &Repository, to: &str) {
        let mut held = self.held();
        let last = held.entry(repository.clone()).or_default();
        last.others += 1;
        (last.before, last.to) = (to.to_string(), to.to_string());
    }

    /// How many moves of others there were in `repository`, whose records were just found at `tip`.
    pub(crate) fn others(&self, repository: &Repository, tip: &str) -> u64 {
        let mut held = self.held();
        let last = held.entry(repository.clone()).or_default();
        if last.to == tip {
            last.before.clone_from(&last.to);
        } else if last.before != tip {
            last.others += 1;
            (last.before, last.to) = (tip.to_string(), tip.to_string());
        }
        last.others
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_put_back_to_before_the_last_write_were_moved_by_another_and_a_write_under_way_was_not(
    ) {
        let (ours, widget) = (Ours::default(), Repository::parse("acme/widget").unwrap());
        let at = |tip: &str| ours.others(&widget, tip);
        let first = at("one");
        ours.writes(&widget, "one", "two");
        assert_eq!(at("one"), first, "the ref has not followed yet");
        assert_eq!(at("two"), first);
        assert_eq!(at("one"), first + 1, "somebody put them back");
        // and the next write goes on from there
        ours.writes(&widget, "one", "three");
        assert_eq!(at("three"), first + 1);
    }
}
