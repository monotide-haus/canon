//! How often this thread did the work one command must not repeat (#374), for the tests that hold the counts: a clock in a
//! test says nothing on a busy machine.

use std::cell::RefCell;
use std::collections::BTreeMap;

/// What this thread has worked out so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Work {
    /// Briefs read and judged for a subject ([`crate::brief::brief_of`]).
    pub briefs: usize,
    /// Sortings of a subject's changes ([`crate::brief::governing`]).
    pub governed: usize,
    /// Parses of a `canon.yaml` for what it says about briefs ([`crate::one_answer::parse_config`]).
    pub configs: usize,
    /// Judgements of a recorded approval against the brief's text, by change ([`crate::brief::approval_in`]).
    pub approvals: BTreeMap<String, usize>,
    /// Reads of every stored version of the subjects, to tell whether a change shipped.
    pub subject_histories: usize,
    /// Parses of the record index ([`crate::record_scope`]).
    pub index_parses: usize,
    /// Listings of the record files of a kind for the record index, by `<side>/<kind>`.
    pub listings: BTreeMap<String, usize>,
}

thread_local! {
    static DONE: RefCell<Work> = RefCell::default();
}

impl Work {
    /// What was done after `before`.
    #[must_use]
    pub fn since(mut self, before: &Work) -> Work {
        self.briefs -= before.briefs;
        self.governed -= before.governed;
        self.configs -= before.configs;
        self.subject_histories -= before.subject_histories;
        self.index_parses -= before.index_parses;
        for (done, earlier) in [
            (&mut self.approvals, &before.approvals),
            (&mut self.listings, &before.listings),
        ] {
            for (key, count) in earlier {
                if let Some(now) = done.get_mut(key) {
                    *now -= count;
                }
            }
            done.retain(|_, count| *count > 0);
        }
        self
    }
}

/// The work of this thread since it started.
pub fn on_this_thread() -> Work {
    DONE.with_borrow(Clone::clone)
}

pub(crate) fn add(count: impl FnOnce(&mut Work)) {
    DONE.with_borrow_mut(count);
}
