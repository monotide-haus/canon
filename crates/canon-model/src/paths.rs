//! Canonical repo-relative locations of everything canon produces in a
//! consumer repo.
//!
//! Every canon-made artifact lives under the single `.canon/` directory
//! so a user can opt out by deleting `canon.yaml` + `.canon/` (plus the
//! `.claude`/`.codex` hook entries `canon gate install-hooks` wrote).
//! Only `canon.yaml` itself stays at the repo root — it is the anchor
//! the nearest-ancestor repo-root walk discovers.
//!
//! These are DEFAULTS: where a `canon.yaml` key can override a location
//! (`learn.root`, …), the explicit value wins. But
//! every default is defined HERE, once — a crate hardcoding its own
//! `".canon/…"` literal instead of naming a constant from this module
//! is a bug (the pre-`.canon` layout drifted exactly that way, with
//! `canon/ledger` duplicated across crates).

use std::path::{Component, Path, PathBuf};

/// Whether a part of `path` is git's own folder, in any case of its letters.
pub fn names_git_folder(path: impl AsRef<Path>) -> bool {
    path.as_ref()
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
}

/// The variable a canon server sets on every run of canon.
pub const SERVED_ENV: &str = "CANON_SERVED";

/// Whether `value`, a path relative to the folder `repo`, is refused as a place of a served run: outside the folder or in
/// git's own, links followed as far as it exists. A link that leads to nothing is refused too.
#[must_use]
pub fn leads_out(repo: &Path, value: impl AsRef<Path>) -> bool {
    let Ok(repo) = repo.canonicalize() else {
        return true;
    };
    let mut at = repo.clone();
    for part in value.as_ref().components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                at.pop();
            }
            Component::RootDir | Component::Prefix(_) => at = PathBuf::from(part.as_os_str()),
            Component::Normal(name) => {
                at.push(name);
                if at.symlink_metadata().is_ok_and(|meta| meta.is_symlink()) {
                    // a link that leads nowhere is refused
                    let Ok(followed) = at.canonicalize() else {
                        return true;
                    };
                    at = followed;
                }
            }
        }
    }
    at.strip_prefix(&repo).map_or(true, names_git_folder)
}

/// Whether `value` names a place below the folder `dir`: plain names alone (`./` aside), and still inside it, and in no
/// folder of git's, when links are followed.
#[must_use]
pub fn names_below(dir: &Path, value: &str) -> bool {
    let mut parts = Path::new(value)
        .components()
        .filter(|part| *part != Component::CurDir)
        .peekable();
    parts.peek().is_some()
        && parts.all(|part| matches!(part, Component::Normal(_)))
        && !leads_out(dir, value)
}

/// The settings of `canon.yaml` that name a place canon reads or writes: each setting's key, and the path it names.
pub fn named_places(settings: &serde_yaml::Value) -> Vec<(&'static str, &str)> {
    let roots = settings["specs"]["roots"].as_sequence();
    let sources = settings["plans"]["sources"].as_sequence();
    let mut places = Vec::new();
    for root in roots.into_iter().flatten() {
        places.push(("specs.roots[].root", &root["root"]));
        let former = root["former_roots"].as_sequence().into_iter().flatten();
        places.extend(former.map(|former| ("specs.roots[].former_roots", former)));
    }
    places.extend([
        ("workflows.root", &settings["workflows"]["root"]),
        ("workflows.scale", &settings["workflows"]["scale"]),
        ("learn.root", &settings["learn"]["root"]),
        (
            "learn.demotion.strategies_root",
            &settings["learn"]["demotion"]["strategies_root"],
        ),
        ("roadmap.path", &settings["roadmap"]["path"]),
        ("roadmap.status_path", &settings["roadmap"]["status_path"]),
    ]);
    places.extend(
        sources
            .into_iter()
            .flatten()
            .map(|source| ("plans.sources[].root", &source["root"])),
    );
    // the module map is written `<file>#<anchor>`
    let map = settings["briefs"]["require_refs"]["modules"]["map"]
        .as_str()
        .map(|map| map.split_once('#').map_or(map, |(file, _)| file));
    places
        .into_iter()
        .filter_map(|(setting, value)| value.as_str().map(|value| (setting, value)))
        .chain(map.map(|file| ("briefs.require_refs.modules.map", file)))
        .collect()
}

/// The single directory holding everything canon produces.
pub const CANON_DIR: &str = ".canon";

/// Ledger record root (Hive `kind=…/` partitions + the divergence
/// staging dir).
pub const LEDGER_DIR: &str = ".canon/ledger";

/// The default spec root (`specs.roots[]` entry `id: root`, 0.17 D1):
/// the authored `.feature` corpus, at
/// `kind=feature/area=<area>/<surface>.feature` beneath it. Used when
/// `canon.yaml` has no `specs:` section, and written by `canon init`.
/// Authored and git-tracked: no canon `.gitignore` line may cover it.
pub const SPECS_DIR: &str = ".canon/specs";

/// The sqlite database file holding `task` and `run` records.
pub const PROGRESS_DB_FILE: &str = ".canon/progress.db";

/// The `.gitignore` line covering the sqlite db + its WAL/SHM siblings.
pub const PROGRESS_DB_GITIGNORE: &str = ".canon/progress.db*";

/// The name [`PROGRESS_DB_FILE`] had before 0.51. Nothing opens it: a command that would open the progress database
/// refuses while it exists (`STORAGE_MIGRATION_REQUIRED`), and `canon migrate` moves it to [`PROGRESS_DB_FILE`].
pub const LEGACY_PROGRESS_DB: &str = ".canon/hot.db";

/// The `.gitignore` line canon 0.50 and earlier wrote for [`LEGACY_PROGRESS_DB`]; `canon migrate` replaces it with
/// [`PROGRESS_DB_GITIGNORE`].
pub const LEGACY_PROGRESS_DB_GITIGNORE: &str = ".canon/hot.db*";

/// Warm trajectory store (rebuildable parquet, gitignored). Overridable
/// via `learn.root`.
pub const LEARN_DIR: &str = ".canon/learn";

/// The `.gitignore` line covering [`LEARN_DIR`].
pub const LEARN_GITIGNORE: &str = ".canon/learn/";

/// Promoted, git-tracked strategy tier. Overridable via
/// `learn.demotion.strategies_root`.
pub const STRATEGIES_DIR: &str = ".canon/strategies";

/// The profile that says which vocabulary plugins are active, at the repository's root. A server keeps it beside
/// `canon.yaml`.
pub const PROJECT_FILE: &str = "canon.project.yaml";

/// Typed-vocabulary plugin root (authored). Overridable via the `vocabDir` of [`PROJECT_FILE`].
pub const VOCAB_DIR: &str = ".canon/vocab/";

/// Ledger-overlay plugin root (authored).
pub const PLUGINS_DIR: &str = ".canon/plugins";

/// The gate's policy expressions (authored).
pub const POLICY_FILE: &str = ".canon/policy.yaml";

/// Who approved the policy, and which bytes (`canon policy approve`;
/// authored, git-tracked).
pub const POLICY_APPROVAL_FILE: &str = ".canon/policy.approval.json";

/// Canon's own plan source (authored, git-tracked): one
/// `<CHANGES_DIR>/<slug>/` per change, holding its `brief.md` (the
/// human's `Approved:` line lives there) and `tasks.md`. `canon changes
/// create` writes it; every plan reader reads it with no `plans:` entry. A
/// change imported from an external plan gets only a `brief.md` here,
/// whose `Source:` line points at the external document.
pub const CHANGES_DIR: &str = ".canon/changes";

/// `canon report`'s generated-never-edited markdown output.
pub const REPORT_FILE: &str = ".canon/REPORT.md";

/// `canon report --snapshot` / `canon dashboard` parquet snapshot dir.
pub const DASHBOARD_SNAPSHOT_DIR: &str = ".canon/dashboard-snapshot";

/// The `.gitignore` line covering [`DASHBOARD_SNAPSHOT_DIR`]: regenerated
/// by every `canon dashboard` and `canon report --snapshot`.
pub const DASHBOARD_SNAPSHOT_GITIGNORE: &str = ".canon/dashboard-snapshot/";

/// Ingest bookkeeping root (per-source watermark cursors live below).
pub const INGEST_DIR: &str = ".canon/ingest";

/// Per-source ingest watermark cursors.
pub const INGEST_CURSORS_DIR: &str = ".canon/ingest/cursors";

/// The pre-commit gate script `canon gate install-hooks` materializes.
pub const PRE_COMMIT_SCRIPT: &str = ".canon/scripts/canon-gate-pre-commit.sh";

/// Where `canon migrate --commit` keeps the original bytes of every file it
/// rewrites or removes, one `<timestamp>/` directory per run with the files'
/// own relative paths below it (0.28 D9).
pub const MIGRATE_BACKUP_DIR: &str = ".canon/migrate-backup";

/// The `.gitignore` line covering [`MIGRATE_BACKUP_DIR`]: the backup is local, never committed.
pub const MIGRATE_BACKUP_GITIGNORE: &str = ".canon/migrate-backup/";

/// Content-addressed store of the bytes `canon evidence add --artifact/
/// --report` bound, one file per digest at `<ARTIFACTS_SHA256_DIR>/<hex>`.
/// Authored (no source regenerates a rewritten report's old bytes), so
/// it is git-tracked, never ignored.
pub const ARTIFACTS_SHA256_DIR: &str = ".canon/artifacts/sha256";

/// The read-access audit log `canon query`/`export`/`purge` append to.
/// Local operator state, never committed: `canon init` ignores its
/// directory ([`AUDIT_GITIGNORE`]).
pub const ACCESS_AUDIT_FILE: &str = ".canon/audit/access.jsonl";

/// The `.gitignore` line covering [`ACCESS_AUDIT_FILE`]'s directory.
pub const AUDIT_GITIGNORE: &str = ".canon/audit/";

/// The `.gitignore` line covering the default ledger's `Scenario` index
/// (`kind=scenario/` under [`LEDGER_DIR`]): derived from the `.feature`
/// files, and rebuilt by every reader of it when stale (0.16 D2), so
/// `canon init` keeps it out of git.
pub const SCENARIO_INDEX_GITIGNORE: &str = ".canon/ledger/kind=scenario/";

/// The `.gitignore` line covering the archive of superseded `Scenario`
/// index versions (`kind=scenario/` under `.canon/archive`): every rewrite
/// of the derived index moves the previous version there, so it is as
/// derived as the index itself. No reader needs it for correctness; only
/// `canon query --history --kind scenario` lists it.
pub const SCENARIO_ARCHIVE_GITIGNORE: &str = ".canon/archive/kind=scenario/";

/// The advisory lock `canon inventory sync` and every reader's
/// stale-index refresh hold while they write the scenario index, so two
/// of them never index the same change twice. An OS file lock
/// (`flock`/`LockFileEx`), released when the holder exits — even when it
/// is killed — so the file never goes stale and is never deleted. Local
/// state, so `canon init` ignores it.
pub const SCENARIO_INDEX_LOCK_FILE: &str = ".canon/scenario-index.lock";

/// The advisory lock every write to the evidence artifact store
/// ([`ARTIFACTS_SHA256_DIR`]) holds from its "already stored?" check to
/// its last rename or rollback, so a rollback never removes a blob
/// another writer published or counted as stored. An OS file lock
/// (`flock`/`LockFileEx`), released when the holder exits — even when it
/// is killed — so the file never goes stale and is never deleted. Local
/// state, so `canon init` ignores it.
pub const ARTIFACT_STORE_LOCK_FILE: &str = ".canon/artifact-store.lock";

/// The advisory lock every committed destructive command (`purge`, `artifacts prune`, `migrate`, `ledger compact`)
/// holds from the moment it recomputes its plan to its last effect, and every other command that writes what such a plan reads
/// holds while it writes, so the plan cannot change between the check of its digest and the effects it makes (atip/1 12.7). An
/// OS file lock (`flock`/`LockFileEx`), released when the holder exits — even when it is killed — so the file never goes stale
/// and is never deleted. Local state, so `canon init` ignores it. It is taken before the scenario-index lock and the
/// artifact-store lock, never after them.
pub const REPO_WRITE_LOCK_FILE: &str = ".canon/repo-write.lock";

/// The database of the works of a repository without a server: who holds one, the drafts, and what the records say of each,
/// read from them again when it is gone.
pub const WORKS_DB_FILE: &str = ".canon/works.db";

/// The `.gitignore` line covering [`WORKS_DB_FILE`] and the files SQLite keeps beside it.
pub const WORKS_DB_GITIGNORE: &str = ".canon/works.db*";

/// The `.gitignore` line that brings the events of the works back into git where [`LEDGER_IGNORED`] leaves the whole ledger out.
pub const WORK_EVENTS_KEPT: &str = "!.canon/ledger/kind=work_event/";

/// The same for the lines about items.
pub const ITEM_EVENTS_KEPT: &str = "!.canon/ledger/kind=item_event/";

/// The same for the lines about directives.
pub const DIRECTIVE_EVENTS_KEPT: &str = "!.canon/ledger/kind=directive_event/";

/// The `.gitignore` line of a repository that names each kind it keeps in git.
pub const LEDGER_IGNORED: &str = ".canon/ledger/*";

/// The directory of the derived search index (`canon search`, `canon trace`): rebuilt from the records,
/// the briefs and the `.feature` files whenever one of them changed, so it is never committed. The first
/// build also writes a `.gitignore` of `*` in it, so the index stays out of git before `canon init` has
/// added [`INDEX_GITIGNORE`] to the repo's own.
pub const INDEX_DIR: &str = ".canon/index";

/// The search index file (a SQLite database; the `-wal` and `-shm` files SQLite adds beside it are in the
/// same ignored directory).
pub const INDEX_FILE: &str = ".canon/index/search.db";

/// The derived index of what each record file says about others, which a read of one change (`canon changes get`) picks
/// its files by (#374): rebuilt from the records and the `.feature` files, file by file, as they change.
pub const RECORD_INDEX_FILE: &str = ".canon/index/records.json";

/// The code trees a read of one change has computed, kept for the next one (#374): each commit's by its id, and the
/// working tree's with what it was computed from. Derived from git's repository alone.
pub const CODE_TREE_FILE: &str = ".canon/index/code.json";

/// `HEAD`'s code in an index of git's format, which [`CODE_TREE_FILE`] names by its digest.
pub const CODE_INDEX_FILE: &str = ".canon/index/code.git-index";

/// The `.gitignore` line covering [`INDEX_DIR`].
pub const INDEX_GITIGNORE: &str = ".canon/index/";

/// The format-version marker written by `canon init` and `canon migrate --commit`. Tracked in git; one line, the version of
/// canon that last changed how the records are laid out ([`FORMAT_VERSION`]).
pub const FORMAT_FILE: &str = ".canon/format";

/// Current repository format version string stored in [`FORMAT_FILE`].
pub const FORMAT_VERSION: &str = "0.63.1";

/// Tells git to leave the bytes of an evidence file alone: a file is held against the hash in its name, and with
/// `core.autocrlf` git would write another line end. Tracked in git.
pub const RECORD_ATTRIBUTES_FILE: &str = ".canon/.gitattributes";

/// The line of [`RECORD_ATTRIBUTES_FILE`].
pub const RECORD_ATTRIBUTES_LINE: &str = "*.jsonl -text";

/// What a [`RECORD_ATTRIBUTES_FILE`] that holds `text` has to hold: [`RECORD_ATTRIBUTES_LINE`] added at its end, the rest kept;
/// `None` when the line is there.
pub fn with_record_attributes(text: &str) -> Option<String> {
    let line = RECORD_ATTRIBUTES_LINE;
    let is_there = text
        .lines()
        .any(|held| held.split_whitespace().eq(line.split_whitespace()));
    (!is_there).then(|| {
        let end = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        format!("{text}{end}{line}\n")
    })
}

/// Local runtime directory for `canon migrate` crash-safe journal and pre-migration backups (gitignored).
pub const MIGRATE_DIR: &str = ".canon/migrate";

/// The `.gitignore` line covering [`MIGRATE_DIR`].
pub const MIGRATE_GITIGNORE: &str = ".canon/migrate/";

/// Crash-safe migration journal written atomically inside [`MIGRATE_DIR`].
pub const MIGRATE_JOURNAL_FILE: &str = ".canon/migrate/journal.json";

/// Pre-migration copy of `.canon/progress.db` kept for `--abort` / `--restore-progress`.
pub const MIGRATE_PROGRESS_BEFORE_FILE: &str = ".canon/migrate/progress.db.before";

/// Pre-migration row manifest for `.canon/progress.db`.
pub const MIGRATE_PROGRESS_MANIFEST_FILE: &str = ".canon/migrate/progress.before.json";

/// Tracked 0.57 historical copy directory for retired SSH approval bytes.
pub const HISTORY_057_DIR: &str = ".canon/history/0.57";

/// Gitignored local-only 0.57 historical copy directory for retired gitignored learn strategy bytes.
pub const LEARN_HISTORY_057_DIR: &str = ".canon/learn/history/0.57";

/// Manifest inside [`LEARN_HISTORY_057_DIR`] mapping retired local-only strategy originals.
pub const LEARN_HISTORY_057_MANIFEST: &str = ".canon/learn/history/0.57/manifest.json";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_product_path_lives_under_the_canon_dir() {
        let all = [
            LEDGER_DIR,
            SPECS_DIR,
            PROGRESS_DB_FILE,
            PROGRESS_DB_GITIGNORE,
            LEARN_DIR,
            STRATEGIES_DIR,
            VOCAB_DIR,
            PLUGINS_DIR,
            POLICY_FILE,
            POLICY_APPROVAL_FILE,
            REPORT_FILE,
            DASHBOARD_SNAPSHOT_DIR,
            INGEST_DIR,
            INGEST_CURSORS_DIR,
            PRE_COMMIT_SCRIPT,
            MIGRATE_BACKUP_DIR,
            ARTIFACTS_SHA256_DIR,
            ACCESS_AUDIT_FILE,
            AUDIT_GITIGNORE,
            LEARN_GITIGNORE,
            DASHBOARD_SNAPSHOT_GITIGNORE,
            MIGRATE_BACKUP_GITIGNORE,
            SCENARIO_INDEX_GITIGNORE,
            SCENARIO_ARCHIVE_GITIGNORE,
            SCENARIO_INDEX_LOCK_FILE,
            ARTIFACT_STORE_LOCK_FILE,
            REPO_WRITE_LOCK_FILE,
            INDEX_DIR,
            INDEX_FILE,
            RECORD_INDEX_FILE,
            CODE_TREE_FILE,
            CODE_INDEX_FILE,
            INDEX_GITIGNORE,
            WORKS_DB_FILE,
            WORKS_DB_GITIGNORE,
        ];
        for path in all {
            assert!(
                path.strip_prefix(CANON_DIR)
                    .is_some_and(|rest| rest.is_empty()
                        || rest.starts_with('/')
                        || rest.starts_with('.')),
                "{path} escapes {CANON_DIR}/ — the opt-out contract (delete canon.yaml + .canon/) would break"
            );
        }
    }
}
