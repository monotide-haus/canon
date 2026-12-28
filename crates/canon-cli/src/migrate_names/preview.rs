//! The renamed copy of the ledger that a preview reads.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use super::planning::files_under;
use super::planning::rel;
use super::planning::roots;
use super::FileMove;
use super::Plan;

// ------------------------------------------------------------------- preview

/// A scratch repo holding the ledger and archive under their new names (what the downstream steps of a preview
/// judge): `canon.yaml`, the renamed copies, and nothing else. Removed on drop.
#[derive(Debug)]
pub struct Scratch {
    dir: PathBuf,
    ledger: PathBuf,
}

impl Scratch {
    /// The scratch repo root.
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// The renamed copy of the ledger root.
    pub fn ledger_root(&self) -> &Path {
        &self.ledger
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Builds the [`Scratch`] of `plan` over `repo`: every file of the ledger and its archive, at the name `plan` gives it.
pub fn scratch(repo: &Path, config: &str, plan: &Plan) -> Result<Scratch, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "canon-migrate-preview-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let made = (|| -> Result<PathBuf, String> {
        std::fs::write(dir.join("canon.yaml"), config).map_err(|e| e.to_string())?;
        let real_ledger = canon_gate::GateCtx::from_repo(repo).ledger_root;
        let moved: BTreeMap<String, &FileMove> =
            plan.moves.iter().map(|m| (m.from.clone(), m)).collect();
        let mut copied = BTreeSet::new();
        for root in roots(&real_ledger).into_iter().take(2) {
            let mut files = Vec::new();
            files_under(&root, &mut files);
            for file in files {
                let from = rel(repo, &file);
                let (to, bytes) = match moved.get(&from) {
                    Some(m) if m.rewritten => (m.to.clone(), m.new_bytes.clone()),
                    Some(m) => (
                        m.to.clone(),
                        canon_store::eio::read(&file).map_err(|e| e.to_string())?,
                    ),
                    None => (
                        from,
                        canon_store::eio::read(&file).map_err(|e| e.to_string())?,
                    ),
                };
                let target = dir.join(&to);
                if copied.insert(to) {
                    if let Some(parent) = target.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    std::fs::write(&target, bytes).map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(dir.join(rel(repo, &real_ledger)))
    })();
    match made {
        Ok(ledger) => Ok(Scratch { dir, ledger }),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(format!(
                "could not build the preview of the renamed ledger: {e}"
            ))
        }
    }
}
