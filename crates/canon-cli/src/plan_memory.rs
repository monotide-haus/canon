//! The plan this session was last shown (ATIP-0041 1.6): each preview notes its digest, so that its commit needs none.
//!
//! A note holds the digest alone, under [`DIRECTORY`] of the git directory around the directory canon runs in, as
//! `<request>/<party>-<words>`: three hashes, so no value of a request or of a session names a path. `<request>` covers the
//! operation, the repository and every argument but the controls and the words a person adds when deciding
//! ([`crate::safety::words_of`]); `<words>` covers those. A note is a help, not a record: without a session, outside git,
//! on a canon server or where it cannot be written there is none, and the commit needs `--plan-digest`.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::brief_approve::sha256_hex;

/// `planMemory.directory` of every operation that remembers.
pub const DIRECTORY: &str = ".git/canon/plans";

/// What a canon server sets for the caller of a run. The session arrives with such a request and callers may share a token,
/// so a server remembers nothing.
const SERVER_TOKEN: &str = "CANON_TOKEN_NAME";

/// The session a plan is remembered for: `CANON_SESSION`, else the harness's own, never an argument.
pub(crate) fn party() -> Option<String> {
    if std::env::var_os(SERVER_TOKEN).is_some() {
        return None;
    }
    crate::shown::session(None)
}

fn hash(value: &Value) -> Option<String> {
    Some(sha256_hex(atip::jcs::to_string(value).ok()?.as_bytes()))
}

/// The note of the request of this run.
pub(crate) struct Note {
    dir: PathBuf,
    party: String,
    words: Map<String, Value>,
}

impl Note {
    /// The note of the request of this run; none where nothing is remembered.
    pub(crate) fn of_call() -> Option<Note> {
        let call = crate::call::get()?;
        let party = sha256_hex(party()?.as_bytes());
        let git = crate::shown::git_dir(&std::env::current_dir().ok()?)?;
        let spoken = crate::safety::words_of(&call.operation);
        let mut words = Map::new();
        let mut rest = Map::new();
        for (name, value) in &call.arguments {
            if atip::step::is_control(name) || name == "idempotencyKey" {
                continue;
            }
            if !spoken.contains(&name.as_str()) {
                rest.insert(name.clone(), value.clone());
            } else if call.carried.contains_key(name) {
                // a default is no word somebody said
                words.insert(name.clone(), value.clone());
            }
        }
        let repo = rest.get("repo").and_then(Value::as_str).unwrap_or(".");
        let repo =
            std::fs::canonicalize(crate::context::resolve_repo_root(Path::new(repo))).ok()?;
        let request = hash(&serde_json::json!([
            call.operation,
            repo.to_string_lossy(),
            rest
        ]))?;
        Some(Note {
            dir: git.join("canon/plans").join(request),
            party,
            words,
        })
    }

    fn file(&self, words: &Map<String, Value>) -> Option<PathBuf> {
        let words = hash(&Value::Object(words.clone()))?;
        Some(self.dir.join(format!("{}-{words}", self.party)))
    }

    /// Notes `digest` as the plan of this request, replacing an earlier one.
    pub(crate) fn write(&self, digest: &str) {
        let Some(file) = self.file(&self.words) else {
            return;
        };
        if std::fs::create_dir_all(&self.dir).is_ok() {
            // a note that cannot be written is none: the preview never fails for it
            let _ = std::fs::write(file, digest);
        }
    }

    /// The digest this session was shown for this request.
    pub(crate) fn read(&self) -> Option<String> {
        crate::shown::noted(&self.file(&self.words)?)
    }

    /// The note files of this request with some of its words left out, the ones that hold most first.
    fn fewer_words(&self) -> impl Iterator<Item = PathBuf> + '_ {
        let names: Vec<&String> = self.words.keys().collect();
        let mut kept: Vec<u32> = (0..(1_u32 << names.len()) - 1).collect();
        kept.sort_by_key(|mask| Reverse(mask.count_ones()));
        kept.into_iter().filter_map(move |mask| {
            let words = names
                .iter()
                .enumerate()
                .filter(|(at, _)| mask & (1 << at) != 0)
                .map(|(_, name)| ((*name).clone(), self.words[name.as_str()].clone()))
                .collect();
            self.file(&words)
        })
    }

    /// The digest a preview of this request with fewer words showed this session.
    pub(crate) fn shown_with_fewer_words(&self) -> Option<String> {
        self.fewer_words()
            .find_map(|file| crate::shown::noted(&file))
    }

    /// Uses up what this request, with all its words or fewer, was shown; whether its own note was there, which only one of
    /// two commits can take.
    pub(crate) fn take(&self) -> bool {
        for file in self.fewer_words() {
            let _ = std::fs::remove_file(file);
        }
        self.file(&self.words)
            .is_some_and(|file| std::fs::remove_file(file).is_ok())
    }
}
