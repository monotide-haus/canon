//! `canon migrate`'s ledger renaming (0.30 `ledger-naming`, design migration steps 1–9).
//!
//! A 0.29 repo names its records by the 0.29 rule: an `area=` level, a 12-hex
//! digest, `kind=evidence_record/`. This module computes, applies and (if a step
//! fails, or on request of a test) reverts the move to the one 0.30 rule of
//! `canon_model::layout`:
//!
//! 1. **Refuses** while a moved path has uncommitted changes (the caller checks
//!    [`Plan::moved_paths`]), while a destination exists or two files would take
//!    one name with different bytes, and while `_staging` holds the trace of an
//!    interrupted promote (a committed record whose `staging_id` is the 12-hex
//!    digest of a staged body). Other staged records move like the ledger.
//! 2. **Records the old world first.** Every evidence file's 0.29 key (task id,
//!    then scenario id, then run id, `unscoped` otherwise; no project, no tag),
//!    its 12-hex file digest, the 12-hex digest of its typed body and its old
//!    body's sha256 are an effect of the plan, so the plan digest covers them,
//!    and [`OldEvidence`] is what the pre-0.23 review pin conversion judges legacy
//!    pins against, through the frozen 0.29 functions of [`v029`], which restore
//!    `kind: "evidence_record"` before hashing.
//! 3. The renaming runs **before every other migrate step**.
//! 4. Ledger, archive, staging and overlay files move (an evidence body's kind
//!    value changes and its digest is recomputed).
//! 5. The sqlite rows of the progress database are re-keyed through the same plan.
//! 6. `.gitignore` negations naming `kind=evidence_record` are rewritten.
//! 7. Every rewritten file is backed up under
//!    `.canon/migrate-backup/`, with a journal ([`JOURNAL`]) of the moves and of
//!    the old keys; [`revert`] restores the backup and reverts the moves.
//! 8. A second run finds nothing to move: [`plan`] is empty.
//!
//! The stored rows and files of the record kinds canon 0.39 retired (`session`, `event`) are left alone here (`canon migrate` deletes
//! them in a step of its own) and every step that walks the ledger or the database skips the two kinds.

mod applying;
mod planning;
mod preview;
mod reverting;
mod tree;

pub use applying::{apply, backup_dir, revert, rewrite_gitignore};
pub use planning::plan;
pub(crate) use planning::roots;
pub use preview::{scratch, Scratch};
pub use reverting::{
    find_backup, revert_apply, revert_plan, run_revert, RevertPlan, RevertRefusal,
};
pub use tree::{scope, seal, snapshot};

use canon_store::tier::RowRekey;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

use crate::safety::Effect;

/// The file in the backup directory that lets [`revert`] undo the renaming.
pub const JOURNAL: &str = "names-journal.json";

/// The manifest of the whole-tree snapshot `canon migrate-revert` restores (see [`snapshot`]).
pub const MANIFEST: &str = "tree-manifest.json";

/// The hashes of the scope as the migrate left it (see [`seal`]), which [`revert_plan`] compares the tree against.
pub const SEALED: &str = "tree-after.json";

/// The directory of the backup that holds the snapshot's copies, by repo-relative path.
pub const SNAPSHOT_DIR: &str = ".snapshot";

/// The frozen 0.29 name functions (design: "a frozen copy"). They exist only to
/// judge pre-0.23 review pins, which hold the 0.29 key and 12-hex digest of the
/// evidence files they saw; the live functions of `canon-store` compute the 0.30
/// rule and the live kind value is `evidence`.
pub mod v029;

/// What the plan recorded of one evidence file before it was renamed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OldEvidence {
    /// The 0.29 natural key.
    pub key: String,
    /// The 12-hex digest of the old body as written (the old file name's suffix).
    pub file_digest: String,
    /// The 12-hex digest of the typed record with the 0.29 kind value: what a
    /// review pin's digest is looked up by.
    pub typed_digest: String,
    /// sha256 of the old file's bytes.
    pub body_sha256: String,
}

/// One record file to move.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMove {
    /// Repo-relative, `/`-separated.
    pub from: String,
    pub to: String,
    /// The body changes (an evidence record's kind value), so the file is written anew.
    pub rewritten: bool,
    /// Git tracked the old path.
    pub tracked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<OldEvidence>,
    /// The new bytes of a rewritten file.
    #[serde(skip)]
    pub new_bytes: Vec<u8>,
}

/// The re-keyed rows of one live database, with the table they live in.
#[derive(Debug, Clone, Default)]
pub struct RowPlan {
    pub rekeys: Vec<RowRekey>,
    /// The old bodies of those rows, for [`revert`].
    pub old_bodies: Vec<Value>,
}

/// Everything the renaming would do.
#[derive(Debug, Default)]
pub struct Plan {
    pub moves: Vec<FileMove>,
    /// `.gitignore` lines (1-based) naming `kind=evidence_record`.
    pub gitignore_lines: Vec<usize>,
    /// The re-keyed rows of the progress database. The plan holds no path: the progress step that runs first may move the
    /// file, so [`apply`] re-keys `.canon/progress.db` as that step left it.
    pub sqlite: Option<RowPlan>,
}

impl Plan {
    /// Nothing to move, rewrite or re-key (step 8).
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty() && self.gitignore_lines.is_empty() && self.sqlite.is_none()
    }

    /// Whether any record file or row moves (the part that must run before every other step).
    pub fn renames(&self) -> bool {
        !self.moves.is_empty() || self.sqlite.is_some()
    }

    /// The directories the moves leave or fill, repo-relative: checked for uncommitted changes.
    pub fn moved_paths(&self) -> Vec<String> {
        let mut dirs: BTreeSet<String> = BTreeSet::new();
        for file in &self.moves {
            for path in [&file.from, &file.to] {
                if let Some(index) = path.find("/kind=") {
                    let rest = &path[index + 1..];
                    let kind_dir = rest.split('/').next().unwrap_or(rest);
                    dirs.insert(format!("{}/{kind_dir}", &path[..index]));
                }
            }
        }
        dirs.into_iter().collect()
    }

    /// The repo-relative files [`apply`] rewrites or replaces, which the backup copies first.
    pub fn backed_up(&self) -> Vec<String> {
        let mut paths: Vec<String> = self
            .moves
            .iter()
            .filter(|m| m.rewritten)
            .map(|m| m.from.clone())
            .collect();
        if !self.gitignore_lines.is_empty() {
            paths.push(".gitignore".to_string());
        }
        paths
    }

    /// The old world of every evidence file: what the pre-0.23 pin conversion judges legacy pins against.
    pub fn old_evidence(&self) -> OldWorld {
        OldWorld {
            files: self
                .moves
                .iter()
                .filter_map(|m| m.evidence.clone())
                .map(|e| (e.typed_digest.clone(), e))
                .collect(),
        }
    }

    /// The plan as effects, in the order [`apply`] acts (the record of the old world included).
    pub fn effects(&self) -> Vec<Effect> {
        let mut out = Vec::new();
        for file in &self.moves {
            let mut detail = format!("to {}", file.to);
            if file.rewritten {
                detail.push_str("; kind value becomes `evidence`, digest recomputed");
            }
            if let Some(old) = &file.evidence {
                detail.push_str(&format!(
                    "; was key {}, digest {}, body sha256:{}",
                    old.key, old.file_digest, old.body_sha256
                ));
            }
            out.push(Effect::path("move", file.from.clone()).detail(detail));
        }
        if !self.gitignore_lines.is_empty() {
            out.push(
                Effect::path("rewrite", ".gitignore")
                    .detail("`kind=evidence_record` becomes `kind=evidence`"),
            );
        }
        if let Some(rows) = &self.sqlite {
            out.extend(row_effects(
                "sqlite",
                canon_store::storage::PROGRESS_DB
                    .rsplit('/')
                    .next()
                    .unwrap_or(canon_store::storage::PROGRESS_DB),
                rows,
            ));
        }
        out
    }
}

fn row_effects(backend: &str, table: &str, rows: &RowPlan) -> Vec<Effect> {
    rows.rekeys
        .iter()
        .map(|r| {
            Effect::record(
                "rekey",
                format!("{backend}:{table}:{}:{}:{}", r.from.0, r.from.1, r.from.2),
            )
            .detail(format!("to {}:{}:{}", r.to.0, r.to.1, r.to.2))
        })
        .collect()
}

/// The recorded old world of the evidence files, by the typed digest 0.29 gave their records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OldWorld {
    files: BTreeMap<String, OldEvidence>,
}

impl OldWorld {
    /// The 12-hex file digest of the evidence file whose typed record had `typed_digest`.
    pub fn file_digest(&self, typed_digest: &str) -> Option<&str> {
        self.files.get(typed_digest).map(|e| e.file_digest.as_str())
    }

    /// Every recorded file digest, by typed digest.
    pub fn file_digests(&self) -> BTreeMap<String, String> {
        self.files
            .iter()
            .map(|(typed, e)| (typed.clone(), e.file_digest.clone()))
            .collect()
    }
}
