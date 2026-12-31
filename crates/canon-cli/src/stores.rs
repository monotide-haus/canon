//! Opens a repository's record stores from its `canon.yaml`: the one CLI-side
//! glue every command that reads or writes records goes through before reaching
//! [`canon_store::store::Store`].
//!
//! `canon.yaml` is read for its `storage:` setting only; the old placement keys
//! (`tiers`, `routing`, `aging`, `artifact_store`) are refused here, so every
//! command that opens a store refuses a repository `canon migrate` has not
//! rewritten. The stores themselves open on first use ([`Store`]), so a command
//! that reads only ledger kinds never touches `.canon/progress.db`.

use std::path::Path;

use canon_store::storage::{StorageConfig, StorageError};
use canon_store::store::Store;
use canon_store::tier::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum StoreCliError {
    #[error("reading `{path}`: {source}")]
    ReadCanonYaml {
        path: String,
        source: std::io::Error,
    },
    #[error("`{path}`: {source}")]
    Storage { path: String, source: StorageError },
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// `canon_yaml_path`'s own directory (not the process's CWD): the repository
/// root every `canon.yaml`-relative path resolves against, so `canon` behaves
/// the same wherever it is invoked from within a checkout. `.` when
/// `canon_yaml_path` carries no parent component.
pub fn project_dir(canon_yaml_path: &Path) -> &Path {
    canon_yaml_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// The store of the repository `canon_yaml_path` belongs to, after checking that
/// its `canon.yaml` carries no removed placement key and a valid `storage:` block.
pub fn open_store(canon_yaml_path: &Path) -> Result<Store, StoreCliError> {
    open(canon_yaml_path, false)
}

/// [`open_store`] for a command that only reads: an absent `.canon/progress.db` is
/// read as empty and not created.
pub fn open_store_for_read(canon_yaml_path: &Path) -> Result<Store, StoreCliError> {
    open(canon_yaml_path, true)
}

/// The `storage:` setting of the repository `canon_yaml_path` belongs to.
pub fn read_storage(canon_yaml_path: &Path) -> Result<StorageConfig, StoreCliError> {
    let path = canon_yaml_path.display().to_string();
    let yaml = match canon_store::eio::read_to_string(canon_yaml_path) {
        Ok(yaml) => yaml,
        // No canon.yaml is the default setting (a hook runs in any directory).
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(StorageConfig::default());
        }
        Err(source) => return Err(StoreCliError::ReadCanonYaml { path, source }),
    };
    StorageConfig::from_yaml(&yaml).map_err(|source| StoreCliError::Storage { path, source })
}

fn open(canon_yaml_path: &Path, read_only: bool) -> Result<Store, StoreCliError> {
    read_storage(canon_yaml_path)?;
    Ok(Store::new(project_dir(canon_yaml_path), read_only))
}

/// Write `record` through `store`, treating a byte-identical record that is
/// already stored as success ("idempotent: a re-write of a record already stored
/// is not an error"): the ledger rejects a byte-identical duplicate path instead
/// of silently deduping it, because its Hive path is `{natural_key}__{digest12}`
/// and a resubmission resolves to the same path. `canon runs create`/`end`
/// persist their `Run` through it.
pub(crate) fn persist_idempotent<T: canon_model::envelope::CanonRecord>(
    store: &Store,
    record: &T,
) -> Result<(), StoreError> {
    match store.persist(record) {
        Ok(_) => Ok(()),
        Err(StoreError::DuplicatePath { .. }) => Ok(()),
        Err(err) => Err(err),
    }
}
