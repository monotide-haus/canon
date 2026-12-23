//! What one answer of canon works out once and uses wherever it asks again (`canon-0-62-2-status-cpu`, #374).
//!
//! An answer holds it from [`hold`] until the guard is dropped, on its own thread. It belongs to the answer, never to the
//! process: `canon dashboard` and a batch answer many times, and each answer sees the files as they are when it asks.
//! Without a guard nothing is held, and every caller reads for itself. A command holds it only while it writes nothing that
//! is held here.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use canon_model::{ChangeId, ChangeState};
use serde_yaml::Value;
use sha2::{Digest as _, Sha256};

use crate::brief::Approval;
use crate::change_state::SubjectVersions;

#[derive(Debug, Default)]
struct Held {
    /// The document of each repository's `canon.yaml`; `None` for one that gave none.
    configs: Vec<(PathBuf, Option<Rc<Value>>)>,
    approvals: HashMap<Judged, Approval>,
    subject_versions: Vec<(PathBuf, Rc<SubjectVersions>)>,
}

/// What the judgement of an approval depends on besides `canon.yaml` and the committed texts, neither of which moves while
/// an answer is made.
#[derive(Debug, PartialEq, Eq, Hash)]
struct Judged {
    repo: PathBuf,
    change: ChangeId,
    /// The sha256 of the brief's text.
    text: [u8; 32],
    /// Every decision on the change: when it was made, and the digest an approval recorded. A verdict may rest on an
    /// approval before the newest one.
    decisions: Vec<(chrono::DateTime<chrono::Utc>, Option<String>)>,
}

thread_local! {
    static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

/// While it lives, this thread's answer holds what it worked out ([`hold`]).
#[derive(Debug)]
#[must_use]
pub struct OneAnswer(Option<Held>);

impl Drop for OneAnswer {
    fn drop(&mut self) {
        HELD.set(self.0.take());
    }
}

/// Starts an answer that holds nothing yet. One started within another holds its own, and dropping it gives the outer one
/// back what it held.
pub fn hold() -> OneAnswer {
    OneAnswer(HELD.replace(Some(Held::default())))
}

/// The document of `repo`'s `canon.yaml` the answer holds, read and parsed the first time it is asked for. `None` without
/// an answer, and for a file that is not there, cannot be read or does not parse: the caller then reads it itself and says
/// about it what it always did.
pub(crate) fn config(repo: &Path) -> Option<Rc<Value>> {
    HELD.with_borrow_mut(|held| {
        let held = held.as_mut()?;
        if let Some((_, known)) = held.configs.iter().find(|(of, _)| of == repo) {
            return known.clone();
        }
        let read = canon_store::eio::read_to_string(repo.join("canon.yaml"))
            .ok()
            .and_then(|text| parse_config(&text).ok())
            .map(Rc::new);
        held.configs.push((repo.to_path_buf(), read.clone()));
        read
    })
}

/// What `judge` says of the approval of `change` for the brief `text`, where `group` is every state of the change: asked
/// once for each text and history of an answer.
pub(crate) fn approval(
    repo: &Path,
    change: &ChangeId,
    group: &[&ChangeState],
    text: &str,
    judge: impl FnOnce() -> Approval,
) -> Approval {
    let judge = || {
        crate::work_count::add(|work| {
            *work
                .approvals
                .entry(change.as_str().to_string())
                .or_default() += 1;
        });
        judge()
    };
    if HELD.with_borrow(Option::is_none) {
        return judge();
    }
    let key = Judged {
        repo: repo.to_path_buf(),
        change: change.clone(),
        text: Sha256::digest(text).into(),
        decisions: group
            .iter()
            .map(|state| (state.envelope.at, state.brief_digest.clone()))
            .collect(),
    };
    if let Some(known) = HELD.with_borrow(|held| held.as_ref()?.approvals.get(&key).cloned()) {
        return known;
    }
    // Judging reads `canon.yaml` through this module, so nothing is borrowed meanwhile.
    let approval = judge();
    HELD.with_borrow_mut(|held| {
        if let Some(held) = held {
            held.approvals.insert(key, approval.clone());
        }
    });
    approval
}

/// The stored versions of every subject of `repo`, which `read` reads: once for an answer.
pub(crate) fn subject_versions(
    repo: &Path,
    read: impl FnOnce() -> SubjectVersions,
) -> Rc<SubjectVersions> {
    let known = HELD.with_borrow(|held| {
        let held = held.as_ref()?;
        let (_, known) = held.subject_versions.iter().find(|(of, _)| of == repo)?;
        Some(Rc::clone(known))
    });
    if let Some(known) = known {
        return known;
    }
    crate::work_count::add(|work| work.subject_histories += 1);
    let versions = Rc::new(read());
    HELD.with_borrow_mut(|held| {
        if let Some(held) = held {
            held.subject_versions
                .push((repo.to_path_buf(), Rc::clone(&versions)));
        }
    });
    versions
}

/// The text of a `canon.yaml` as a document.
pub(crate) fn parse_config(text: &str) -> Result<Value, serde_yaml::Error> {
    crate::work_count::add(|work| work.configs += 1);
    serde_yaml::from_str(text)
}

#[cfg(test)]
mod tests {
    use canon_model::{Actor, ChangeDecision, Envelope, RecordKind, RoleId};

    use super::*;

    fn approved(change: &ChangeId, minute: u32, digest: &str) -> ChangeState {
        let at = chrono::DateTime::from_timestamp(i64::from(minute) * 60, 0).unwrap();
        let actor = Actor::new("ana", RoleId::parse("human").unwrap());
        let envelope = Envelope::new(1, RecordKind::ChangeState, at, actor);
        let state = ChangeDecision::Approved;
        let mut state = ChangeState::new(envelope, change.clone(), state, "ok", Vec::new(), "Ana");
        state.brief_digest = Some(digest.to_string());
        state
    }

    /// A verdict may rest on an approval before the newest, so another one there is another question.
    #[test]
    fn a_verdict_is_held_for_the_text_and_the_whole_history_of_the_change() {
        let _answer = hold();
        let change = ChangeId::parse("cart-save").unwrap();
        let (first, other) = (approved(&change, 1, "a"), approved(&change, 1, "b"));
        let newest = approved(&change, 2, "c");
        let asked = std::cell::Cell::new(0);
        let ask = |earlier: &ChangeState, text: &str| {
            approval(Path::new("r"), &change, &[earlier, &newest], text, || {
                asked.set(asked.get() + 1);
                Approval::Missing
            });
            asked.get()
        };
        assert_eq!(ask(&first, "one"), 1);
        assert_eq!(ask(&first, "one"), 1);
        assert_eq!(ask(&other, "one"), 2);
        assert_eq!(ask(&first, "two"), 3);
    }
}
