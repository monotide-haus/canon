//! The key a write carries, so that the server takes it once.
//!
//! A write whose answer was lost may have been recorded. Its key is kept until an answer came, in
//! `canon/pending/` of the user's state directory (`XDG_STATE_HOME`, else `~/.local/state`), under a digest of the whole
//! request: the same command run again finds it and sends it again, and the server answers with what it did the first time.
//! An answered write forgets its key, so the same command given later on purpose is a write of its own. Only the key is
//! kept, no record and no argument.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

thread_local! {
    /// Keys of remote writes answered inside a `--batch-worker` run, held on disk until the parent
    /// batch finishes printing its report and confirms completion so a partial batch failure
    /// preserves idempotency keys for already-applied elements on retry.
    static BATCH_KEYS: RefCell<Vec<Key>> = const { RefCell::new(Vec::new()) };
}

/// Complete a key once its output has been delivered to the caller: inside a batch worker, keep the
/// key file on disk until [`complete_batch`] is called; outside a batch worker, remove it now.
pub fn finish(key: Key) {
    if std::env::var_os(crate::next::BATCH_CHILD_ENV).is_some() {
        BATCH_KEYS.with(|keys| keys.borrow_mut().push(key));
    } else {
        key.answered();
    }
}

/// Mark every pending key recorded during a batch worker run as answered.
pub fn complete_batch() {
    BATCH_KEYS.with(|keys| {
        for key in keys.borrow_mut().drain(..) {
            key.answered();
        }
    });
}

/// Drop in-memory batch key handles without removing their files on disk, so a retried batch reuses
/// the same idempotency keys for elements that ran before the failure.
pub fn abandon_batch() {
    BATCH_KEYS.with(|keys| keys.borrow_mut().clear());
}

/// How long a key without an answer is used again.
const KEPT_FOR: Duration = Duration::from_hours(24);

/// The key of one write.
#[derive(Debug)]
pub struct Key {
    pub text: String,
    /// Where canon keeps it; `None` for a caller's own, and when no directory takes it.
    file: Option<PathBuf>,
    /// Whether the same command, run again, sends this key again.
    kept: bool,
}

impl Key {
    /// A key the caller gave: it is the caller's to keep.
    pub fn given(text: &str) -> Key {
        Key {
            text: text.to_string(),
            file: None,
            kept: true,
        }
    }

    /// The key of the request whose digest is `fingerprint`: the one an unanswered run left, else a new one, kept.
    pub fn of(fingerprint: &str) -> Key {
        directory().map_or_else(
            || Key {
                kept: false,
                ..Key::given(&ulid::Ulid::new().to_string())
            },
            |dir| Key::in_directory(&dir, fingerprint),
        )
    }

    fn in_directory(dir: &Path, fingerprint: &str) -> Key {
        let file = dir.join(fingerprint);
        if let Some(text) = unanswered(&file) {
            return Key {
                text,
                file: Some(file),
                kept: true,
            };
        }
        let text = ulid::Ulid::new().to_string();
        let kept = canon_store::write_atomic(&file, text.as_bytes()).is_ok();
        Key {
            text,
            file: kept.then_some(file),
            kept,
        }
    }

    /// Whether the same command, run again, sends this key again.
    pub fn is_kept(&self) -> bool {
        self.kept
    }

    /// The write was answered: its key is not used again.
    pub fn answered(&self) {
        if let Some(file) = &self.file {
            // one that stays is used until it is too old, by the same command only
            let _ = std::fs::remove_file(file);
        }
    }
}

/// The key in `file`, when a run left it there less than [`KEPT_FOR`] ago.
fn unanswered(file: &Path) -> Option<String> {
    let age = std::fs::metadata(file).ok()?.modified().ok()?.elapsed();
    if age.is_ok_and(|age| age > KEPT_FOR) {
        return None;
    }
    let text = std::fs::read_to_string(file).ok()?;
    ulid::Ulid::from_string(&text)
        .ok()
        .map(|key| key.to_string())
}

fn directory() -> Option<PathBuf> {
    state("pending")
}

/// `canon/<name>` in the user's state directory; `None` when nothing says where that is.
pub(crate) fn state(name: &str) -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let state = set("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".local/state")))?;
    Some(state.join("canon").join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_used_again_until_its_write_is_answered() {
        let dir = tempfile::tempdir().expect("a directory");
        let first = Key::in_directory(dir.path(), "a");
        let again = Key::in_directory(dir.path(), "a");
        assert!(first.is_kept());
        assert_eq!(first.text, again.text);
        assert_ne!(first.text, Key::in_directory(dir.path(), "b").text);
        again.answered();
        assert_ne!(first.text, Key::in_directory(dir.path(), "a").text);
    }

    #[test]
    fn batch_keys_survive_abandon_and_clear_on_complete() {
        let dir = tempfile::tempdir().expect("a directory");
        let first = Key::in_directory(dir.path(), "item1");
        let first_text = first.text.clone();
        BATCH_KEYS.with(|keys| keys.borrow_mut().push(first));

        // Abandoning on partial batch failure keeps the key file on disk for retry.
        abandon_batch();
        let retried = Key::in_directory(dir.path(), "item1");
        assert_eq!(retried.text, first_text);

        // Completing the batch removes the key file from disk.
        BATCH_KEYS.with(|keys| keys.borrow_mut().push(retried));
        complete_batch();
        let fresh = Key::in_directory(dir.path(), "item1");
        assert_ne!(fresh.text, first_text);
    }
}
