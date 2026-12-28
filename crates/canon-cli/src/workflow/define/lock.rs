//! `.canon/workflows.lock`: a version's digest, where it stands against its lines, and the refusals that follow.

use std::collections::BTreeMap;
use std::path::Path;

use sha2::{Digest as _, Sha256};

use super::config::restore;
use super::{Definitions, Problem, Scale, Version, LOCK_FILE};
use crate::cli_error::CliError;

/// `sha256:` and the hex digest of `bytes`: what a lock line holds.
pub fn digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

/// How a version stands against the lock: its state, and the file and digest the state is about, its own file or the
/// first schema file whose bytes differ.
#[derive(Debug, Clone)]
pub struct Standing<'a> {
    pub state: LockState,
    pub file: &'a str,
    pub digest: &'a str,
    /// Whether `file` is a schema the version names, not the version file.
    pub schema: bool,
}

/// One line the lock holds or should hold for a version.
struct LockLine<'a> {
    key: String,
    file: &'a str,
    digest: &'a str,
}

/// The digest of a schema file that cannot be read: it matches no lock line.
const MISSING: &str = "missing";

/// Whether a version's bytes match `.canon/workflows.lock`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    Locked,
    Unlocked,
    /// The lock holds another digest.
    Changed {
        locked: String,
    },
}

impl LockState {
    pub fn as_str(&self) -> &'static str {
        match self {
            LockState::Locked => "locked",
            LockState::Unlocked => "unlocked",
            LockState::Changed { .. } => "changed",
        }
    }
}

/// `.canon/workflows.lock`.
#[derive(Debug, Clone, Default)]
pub struct Lock {
    pub entries: BTreeMap<String, String>,
    /// The lines as read, so an append keeps them byte for byte.
    pub text: String,
}

impl Definitions {
    /// How the bytes of `key` (`digest`) stand against the lock.
    pub fn lock_state(&self, key: &str, digest: &str) -> LockState {
        match self.lock.entries.get(key) {
            None => LockState::Unlocked,
            Some(locked) if locked == digest => LockState::Locked,
            Some(locked) => LockState::Changed {
                locked: locked.clone(),
            },
        }
    }

    /// The lines the lock holds for `version`: its own file's, then one per schema it names, keyed by the version and
    /// the pointer of the name in its file.
    fn lock_lines<'a>(&'a self, version: &'a Version) -> Vec<LockLine<'a>> {
        let mut lines = vec![LockLine {
            key: version.key.clone(),
            file: &version.file,
            digest: &version.digest,
        }];
        lines.extend(version.schemas.iter().map(|schema| {
            LockLine {
                key: format!("{}#{}", version.key, schema.pointer),
                file: &schema.path,
                digest: self
                    .schemas
                    .get(&schema.path)
                    .and_then(|read| read.digest.as_deref())
                    .unwrap_or(MISSING),
            }
        }));
        lines
    }

    /// How `version` stands against the lock, its schemas included: the first changed file, else unlocked when a line
    /// is missing, else locked.
    pub fn standing<'a>(&'a self, version: &'a Version) -> Standing<'a> {
        let mut state = LockState::Locked;
        for line in self.lock_lines(version) {
            match self.lock_state(&line.key, line.digest) {
                LockState::Locked => {}
                LockState::Unlocked => state = LockState::Unlocked,
                changed @ LockState::Changed { .. } => {
                    return Standing {
                        state: changed,
                        schema: line.key != version.key,
                        file: line.file,
                        digest: line.digest,
                    }
                }
            }
        }
        Standing {
            state,
            file: &version.file,
            digest: &version.digest,
            schema: false,
        }
    }

    /// Every version and the scale file with its file, digest and lock state, in key order. A version whose schema
    /// changed is listed with that schema file and its digest.
    pub fn lock_states(&self) -> Vec<(String, String, String, LockState)> {
        let mut out: Vec<(String, String, String, LockState)> = self
            .versions
            .values()
            .map(|v| {
                let standing = self.standing(v);
                (
                    v.key.clone(),
                    standing.file.to_string(),
                    standing.digest.to_string(),
                    standing.state,
                )
            })
            .collect();
        if let Some(Scale {
            file,
            key: Some(key),
            digest,
            ..
        }) = &self.scale
        {
            out.push((
                key.clone(),
                file.clone(),
                digest.clone(),
                self.lock_state(key, digest),
            ));
        }
        out
    }

    /// The refusal of a version that is not locked or whose bytes changed, `None` when it is locked as it stands.
    pub(crate) fn lock_refusal(key: &str, standing: Standing<'_>) -> Option<CliError> {
        let Standing {
            state,
            file,
            digest,
            schema,
        } = standing;
        match state {
            LockState::Locked => None,
            LockState::Unlocked => Some(super::refusal("WORKFLOW_LOCK_REQUIRED", "WORKFLOW_UNLOCKED", format!("`{key}` ({file}) has no line in {LOCK_FILE}: a version is published by locking it")).field("/workflow").hint(atip::Hint::text(crate::served::or("run `canon workflows lock` and commit .canon/workflows.lock with the definition, then run the command again", "run `canon workflows lock`, then run the command again")))),
            LockState::Changed { locked } => {
                let (subject, remedy) = if schema {
                    (format!("{file} (a schema of `{key}`)"), "put the new rule in a new schema file a new version names")
                } else {
                    (format!("{file} (`{key}`)"), "put the change in a new version file")
                };
                Some(super::refusal("WORKFLOW_LOCK_CONFLICT", "WORKFLOW_CHANGED", format!("{subject} has digest {digest}, but {LOCK_FILE} locked it at {locked}: a published version never changes")).field("/workflow").hint(atip::Hint::text(format!("restore {} and {remedy}, then run `canon workflows lock`", restore(file)))))
            }
        }
    }

    /// The lock text with a line for every version (and its schemas, and the scale file) not yet locked, and the
    /// versions it adds a line for; `None` when nothing is to add.
    pub fn lock_appended(&self) -> Option<(String, Vec<String>)> {
        let mut missing: Vec<(String, String)> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        for version in self.versions.values() {
            let before = missing.len();
            for LockLine { key, digest, .. } in self.lock_lines(version) {
                if digest != MISSING && self.lock_state(&key, digest) == LockState::Unlocked {
                    missing.push((key, digest.to_string()));
                }
            }
            if missing.len() > before {
                keys.push(version.key.clone());
            }
        }
        if let Some(Scale {
            key: Some(key),
            digest,
            ..
        }) = &self.scale
        {
            if self.lock_state(key, digest) == LockState::Unlocked {
                missing.push((key.clone(), digest.clone()));
                keys.push(key.clone());
            }
        }
        if missing.is_empty() {
            return None;
        }
        let mut text = self.lock.text.clone();
        if text.is_empty() {
            text.push_str("# canon workflows lock: the digest of every published workflow and scale version.\n# Written by `canon workflows lock` only; a line is never rewritten. Commit it with the definitions.\n");
        } else if !text.ends_with('\n') {
            text.push('\n');
        }
        for (key, digest) in &missing {
            text.push_str(&format!("{key} {digest}\n"));
        }
        Some((text, keys))
    }
}

pub(crate) fn read_lock(repo: &Path, problems: &mut Vec<Problem>) -> Result<Lock, CliError> {
    let text = match canon_store::eio::read_to_string(repo.join(LOCK_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Lock::default()),
        Err(e) => {
            return Err(crate::read_cause::repo_error(format!(
                "{LOCK_FILE} could not be read: {e}"
            )))
        }
    };
    let mut entries = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        match (parts.next(), parts.next(), parts.next()) {
            (Some(key), Some(digest), None)
                if digest.len() == 71
                    && digest.starts_with("sha256:")
                    && digest[7..]
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
            {
                if entries
                    .insert(key.to_string(), digest.to_string())
                    .is_some()
                {
                    problems.push(Problem::new(
                        LOCK_FILE,
                        "",
                        format!("line {}: `{key}` is locked twice", n + 1),
                    ));
                }
            }
            _ => problems.push(Problem::new(
                LOCK_FILE,
                "",
                format!(
                    "line {}: not `<id>@<version> sha256:<64 hex digits>`",
                    n + 1
                ),
            )),
        }
    }
    Ok(Lock { entries, text })
}
