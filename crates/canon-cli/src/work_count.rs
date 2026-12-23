//! How often this thread did the work one command must not repeat (#374), for the tests that hold the counts: a clock in a
//! test says nothing on a busy machine.

use std::cell::RefCell;

/// What this thread has worked out so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Work {
    /// Briefs read and judged for a subject ([`crate::brief::brief_of`]).
    pub briefs: usize,
    /// Sortings of a subject's changes ([`crate::brief::governing`]).
    pub governed: usize,
    /// Parses of a `canon.yaml` for what it says about briefs ([`crate::one_answer::parse_config`]).
    pub configs: usize,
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
