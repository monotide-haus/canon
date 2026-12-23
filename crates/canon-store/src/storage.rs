//! Where canon keeps its records, and the `canon.yaml` keys that say how.
//!
//! Placement is fixed and cannot be configured: `task`, `handoff` and `run` live in the
//! work tree's own sqlite file ([`PROGRESS_DB`], never committed), every other record kind in the
//! git ledger ([`LEDGER_ROOT`], with the superseded versions in `.canon/archive`).
//! [`placement`] is the one place that says which. The setting is `storage:`:
//!
//! ```yaml
//! storage:
//!   mode: local        # local, the value when the key is absent, and the only one
//!   attachments: git   # git (default) or lfs: how evidence bytes under .canon/artifacts go into git
//! ```
//!
//! A `remote:` block points at a repository of a canon server; the client reads it, and nothing here does.
//!
//! The keys of the settings this key replaced (`tiers`, `routing`, `aging`, `artifact_store`)
//! are refused ([`StorageError::OldKey`]); `canon migrate` rewrites the file.

use canon_model::envelope::RecordKind;
use canon_model::paths;

/// The ledger of the ten committed record kinds, relative to the repository root.
pub const LEDGER_ROOT: &str = paths::LEDGER_DIR;

/// The work tree's sqlite file for `task`, `handoff` and `run`, relative to the repository root.
pub const PROGRESS_DB: &str = paths::PROGRESS_DB_FILE;

/// The name [`PROGRESS_DB`] had before 0.51; see [`progress_db_state`].
pub const LEGACY_PROGRESS_DB: &str = paths::LEGACY_PROGRESS_DB;

/// Which of the two names of the progress database a work tree holds (0.51 gave it its
/// current name, [`PROGRESS_DB`]). Something at a path counts, whatever it is: a directory at the old name is still a file to move
/// or to set aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressDbState {
    /// Nothing at the old name: the database is [`PROGRESS_DB`] (absent or not).
    Current,
    /// Only the old name: `canon migrate` moves it.
    Legacy,
    /// Both names: the user keeps one and sets the other aside before `canon migrate`.
    Both,
}

/// The state of the progress database of the work tree at `repo`. Every path that opens the database asks this first
/// and refuses [`ProgressDbState::Legacy`] and [`ProgressDbState::Both`] without opening or creating anything.
pub fn progress_db_state(repo: &std::path::Path) -> ProgressDbState {
    let present = |relative: &str| std::fs::symlink_metadata(repo.join(relative)).is_ok();
    match (present(LEGACY_PROGRESS_DB), present(PROGRESS_DB)) {
        (false, _) => ProgressDbState::Current,
        (true, false) => ProgressDbState::Legacy,
        (true, true) => ProgressDbState::Both,
    }
}

/// The progress database of a work tree that still has its pre-0.51 name, met where the database was about to be opened.
/// A command that meets it refuses with this, whatever it was doing: [`refused_progress_db`] keeps the first one met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressDbRefusal {
    pub repo: std::path::PathBuf,
    pub state: ProgressDbState,
}

/// Set at run time by the first refusal; the input (the work tree) is not known before.
static REFUSED: std::sync::Mutex<Option<ProgressDbRefusal>> = std::sync::Mutex::new(None);

fn refused() -> std::sync::MutexGuard<'static, Option<ProgressDbRefusal>> {
    REFUSED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `Err` when the work tree at `repo` holds the old name of the progress database; the first refusal is kept for
/// [`refused_progress_db`], so the command's error names it whatever error the caller builds from it.
pub fn require_current_progress_db(repo: &std::path::Path) -> Result<(), ProgressDbRefusal> {
    match progress_db_state(repo) {
        ProgressDbState::Current => Ok(()),
        state => Err(refused()
            .get_or_insert_with(|| ProgressDbRefusal {
                repo: repo.to_path_buf(),
                state,
            })
            .clone()),
    }
}

/// The refusal [`require_current_progress_db`] met first in this process, if it met one.
pub fn refused_progress_db() -> Option<ProgressDbRefusal> {
    refused().clone()
}

/// Forgets it: the process of a batch answers one element after another, and a refusal belongs to the element that met it.
pub fn forget_refused_progress_db() {
    *refused() = None;
}

/// The keys of the placement settings canon no longer reads, in the order a refusal names the first of.
pub const OLD_KEYS: [&str; 4] = ["tiers", "routing", "aging", "artifact_store"];

/// Which store a record kind lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Placement {
    /// The git ledger under [`LEDGER_ROOT`].
    Ledger,
    /// The sqlite file [`PROGRESS_DB`].
    Progress,
}

impl Placement {
    /// `ledger` or `progress`: the `store` value of a purge report and the `source_tier` of a report row.
    pub const fn as_str(self) -> &'static str {
        match self {
            Placement::Ledger => "ledger",
            Placement::Progress => "progress",
        }
    }
}

/// The store `kind` lives in.
pub const fn placement(kind: RecordKind) -> Placement {
    match kind {
        RecordKind::Task | RecordKind::Handoff | RecordKind::Run => Placement::Progress,
        _ => Placement::Ledger,
    }
}

/// How the bytes behind an evidence digest go into git.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Attachments {
    /// Plain files under `.canon/artifacts/sha256`.
    #[default]
    Git,
    /// The same files, which git's LFS filter turns into pointers on `git add`.
    Lfs,
}

impl Attachments {
    pub const fn as_str(self) -> &'static str {
        match self {
            Attachments::Git => "git",
            Attachments::Lfs => "lfs",
        }
    }
}

/// `canon.yaml`'s `storage:` block, resolved. An absent block is [`StorageConfig::default`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StorageConfig {
    pub attachments: Attachments,
}

/// Why `canon.yaml` cannot be read as a storage setting. `field()` is the key that is wrong.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("canon.yaml does not parse: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("canon.yaml has the removed `{key}:` key; run `canon migrate`")]
    OldKey { key: &'static str },
    #[error("canon.yaml `{field}` is not a valid storage setting ({expected})")]
    Invalid {
        field: String,
        expected: &'static str,
    },
}

impl StorageError {
    /// The `canon.yaml` key the refusal names, when it names one.
    pub fn field(&self) -> Option<&str> {
        match self {
            StorageError::Yaml(_) => None,
            StorageError::OldKey { key } => Some(key),
            StorageError::Invalid { field, .. } => Some(field),
        }
    }
}

impl StorageConfig {
    /// Read the storage setting of a `canon.yaml` text. Every other top-level key is not this module's and is ignored.
    pub fn from_yaml(canon_yaml: &str) -> Result<Self, StorageError> {
        let root: serde_yaml::Value = serde_yaml::from_str(canon_yaml)?;
        let Some(root) = root.as_mapping() else {
            return Ok(Self::default());
        };
        if let Some(key) = OLD_KEYS.into_iter().find(|key| root.contains_key(*key)) {
            return Err(StorageError::OldKey { key });
        }
        let invalid = |field: &str, expected| StorageError::Invalid {
            field: field.to_string(),
            expected,
        };
        let mut config = Self::default();
        if let Some(block) = root.get("storage") {
            let Some(block) = block.as_mapping() else {
                return Err(invalid("storage", "a mapping of `mode` and `attachments`"));
            };
            for (key, value) in block {
                match key.as_str() {
                    Some("mode") => {
                        if value.as_str() != Some("local") {
                            return Err(invalid(
                                "storage.mode",
                                "`local`; a repository of a canon server is named by a `remote:` block with `url` and `repository`, without this key",
                            ));
                        }
                    }
                    Some("attachments") => {
                        config.attachments = match value.as_str() {
                            Some("git") => Attachments::Git,
                            Some("lfs") => Attachments::Lfs,
                            _ => return Err(invalid("storage.attachments", "`git` or `lfs`")),
                        };
                    }
                    Some(other) => {
                        return Err(invalid(
                            &format!("storage.{other}"),
                            "only `mode` and `attachments` are known",
                        ))
                    }
                    None => return Err(invalid("storage", "keys are strings")),
                }
            }
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_puts_task_handoff_run_in_the_progress_file_and_the_others_in_the_ledger() {
        let progress: Vec<_> = RecordKind::ALL
            .into_iter()
            .filter(|kind| placement(*kind) == Placement::Progress)
            .collect();
        assert_eq!(
            progress,
            [RecordKind::Task, RecordKind::Run, RecordKind::Handoff]
        );
        assert_eq!(RecordKind::ALL.len() - progress.len(), 14);
    }

    #[test]
    fn no_storage_key_is_local_mode_with_git_attachments() {
        assert_eq!(
            StorageConfig::from_yaml("language: en\n").unwrap(),
            StorageConfig {
                attachments: Attachments::Git
            }
        );
        assert_eq!(
            StorageConfig::from_yaml("").unwrap(),
            StorageConfig::default()
        );
    }

    #[test]
    fn the_closed_values_parse_and_anything_else_names_its_key() {
        assert_eq!(
            StorageConfig::from_yaml("storage: { mode: local, attachments: lfs }\n")
                .unwrap()
                .attachments,
            Attachments::Lfs
        );
        assert_eq!(
            StorageConfig::from_yaml("storage: { mode: local }\n")
                .unwrap()
                .attachments,
            Attachments::Git
        );
        assert_eq!(
            StorageConfig::from_yaml(
                "remote: { url: https://c.example, repository: acme/widget }\n"
            )
            .unwrap(),
            StorageConfig::default()
        );
        for (yaml, field) in [
            ("storage: { mode: cloud }\n", "storage.mode"),
            ("storage: { mode: remote }\n", "storage.mode"),
            ("storage: { attachments: s3 }\n", "storage.attachments"),
            ("storage: { colour: red }\n", "storage.colour"),
            ("storage: local\n", "storage"),
        ] {
            let err = StorageConfig::from_yaml(yaml).unwrap_err();
            assert_eq!(err.field(), Some(field), "{yaml}");
        }
    }

    #[test]
    fn the_old_name_of_the_progress_database_is_told_apart_from_the_new_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
        assert_eq!(progress_db_state(dir.path()), ProgressDbState::Current);
        std::fs::write(dir.path().join(PROGRESS_DB), b"").unwrap();
        assert_eq!(progress_db_state(dir.path()), ProgressDbState::Current);
        std::fs::create_dir_all(dir.path().join(LEGACY_PROGRESS_DB)).unwrap();
        assert_eq!(progress_db_state(dir.path()), ProgressDbState::Both);
        std::fs::remove_file(dir.path().join(PROGRESS_DB)).unwrap();
        assert_eq!(progress_db_state(dir.path()), ProgressDbState::Legacy);
    }

    #[test]
    fn each_removed_key_is_refused_by_name() {
        for key in OLD_KEYS {
            let err = StorageConfig::from_yaml(&format!("{key}: {{}}\n")).unwrap_err();
            assert!(
                matches!(err, StorageError::OldKey { key: found } if found == key),
                "{key}"
            );
        }
    }
}
