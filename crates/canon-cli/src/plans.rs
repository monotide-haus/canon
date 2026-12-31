//! `canon ingest-plans [--dialect <id> --source <path>] [--repo <dir>]
//! [--json]` (s17 P3 `s17-plan-import`): the plan-import connector
//! meets canon-store — the sibling of `crate::artifact_ingest`'s
//! adapter -> normalize -> persist shape, over
//! `canon_ingest::plan_registry`'s `PlanAdapter`s (`superpowers`, s17's
//! reference dialect). `canon-ingest` itself has no `canon-store`
//! dependency (pure scan/parse/normalize domain logic, P1/P2); this
//! module is the one place a `PlanAdapter`'s `Change`/`Task`
//! candidates meet canon-store's validated write
//! (`canon_store::store::Store::persist`, the SAME entry
//! point `canon query`/artifact ingest already share).
//!
//! # Config: `canon.yaml` `plans:` (design D2, task 3.2)
//! `plans: { sources: [{dialect, root}] }`, roots resolved relative to
//! the `canon.yaml` directory. An ABSENT `plans:` section resolves to
//! ZERO configured sources — a clean, explicit no-op, never a hardcoded
//! default root ([`load_plan_sources_from_config`]). A PRESENT section
//! parses STRICTLY (`deny_unknown_fields`): a typo'd key, an
//! unregistered dialect id, or (checked separately, before any scan) a
//! nonexistent source root all fail the command loud, naming the
//! offender.
//!
//! # Canon's own plan source (0.17 D2)
//! `.canon/changes/` ([`canon_model::paths::CHANGES_DIR`], the native
//! `canon` dialect, [`canon_ingest::native_plan_adapter`]) is read ahead
//! of every configured source, with no `plans:` entry, whenever the
//! directory exists: `canon changes create` writes it, so `plans.sources`
//! lists only external plans canon reads. Being first, it owns a change
//! id an external source also carries (design D8 below). `canon.yaml`
//! cannot name it, and the `--dialect`/`--source` one-shot reads only
//! the source it names. A brief there whose `Source:` line points at an
//! external plan is no change of its own; every pass of the source names
//! it (`leftToExternalPlans`, 0.69).
//!
//! # One-shot override (design D2, task 3.3)
//! `--dialect <id> --source <path>` bypasses `canon.yaml` entirely for
//! a single ad-hoc import; either flag without the other fails loud
//! ([`resolve_sources`]).
//!
//! # Watermark cursor (S3 §3 generalized, task 3.4)
//! One [`SourceCursor`] per configured `(dialect, root)` source, under
//! the `<repo>/.canon/ingest/cursors/` root (a distinct filename per
//! source, [`plan_source_cursor_id`]). The gate digests exactly the files
//! the source's dialect reads ([`canon_ingest::PlanAdapter::source_files`];
//! for `superpowers`, the plan documents under its root), never
//! a walk of the whole root: `canon init` writes `root: .`, and a
//! source rooted at a JS repository must not read `node_modules` on
//! every pass (0.14 acceptance rerun G1, where it cost ~10 s per
//! `canon tasks done`). The importer's OWN repo-local write surface (the
//! ledger root `.canon/ledger`, and the `<repo>/.canon/
//! ingest` cursor tree) is still excluded by a canonicalized
//! `starts_with` check computed once per run, so a dialect whose input
//! set could reach them never self-churns. The
//! predicate is content-digest ONLY (never mtime), so a `git checkout`
//! / `touch` that doesn't change bytes never reaches parse. A source
//! is (re-)parsed as a COMPLETE set whenever anything in it changed —
//! never partially, so a multi-file change dir is never re-derived
//! from a partial read. `canon tasks done` re-imports only the change it
//! flipped ([`refresh_change`]) and leaves the cursor alone.
//!
//! # Adoption survives a re-import (0.14 acceptance rerun G9)
//! A plan document never names its subjects; `canon changes create` and
//! `canon subjects adopt` stamp `subject_ids` on a newer change version.
//! Every imported `Change` with no `subject_ids` of its own carries the
//! ones its latest stored version has ([`Adoptions`]; a pre-0.18 version's
//! single `subject_id` reads as one), so a re-import never unlinks an
//! adopted change.
//!
//! # Cross-source `change_id` collision (design D8, task 3.7)
//! Sources are processed in strict config/one-shot order. A
//! `change_id` a LATER source also produces, after an EARLIER source
//! already produced it THIS PASS, is skipped — its `Change` AND every
//! `Task` under that `change_id` — and counted under the later
//! source's `duplicate_change_id` diagnostic. The first-configured
//! occurrence always wins in full; across separate passes, fold-latest
//! governs as usual.
//!
//! # Persistence + the `unwritten` seam (spec, task 3.5)
//! Every accepted candidate persists ONLY through
//! [`Store::persist`] — this driver never writes a record file
//! directly, bypasses validation, or introduces a second write path
//! (connector-never-authority). A `StoreError::DuplicatePath` (an
//! already-identical ledger resubmission) is treated as a successful
//! no-op, mirroring `crate::stores::persist_idempotent`'s
//! discipline. This driver degrades PER RECORD: a
//! `StoreError::StoreUnavailable` (a `.canon/progress.db` that cannot be
//! opened, for the `task` kind) is non-fatal — that ONE candidate
//! degrades into
//! [`PlansOutcome::unwritten_changes`]/[`PlansOutcome::unwritten_tasks`]
//! while every sibling candidate (including a DIFFERENT kind kept in
//! a store that opens) still persists normally. A `canon.yaml` whose
//! `storage:` setting cannot be used, or that still holds a removed
//! placement key, fails this whole command loud
//! ([`PlansError::Open`]). A source with ANY unwritten
//! candidate this pass does NOT advance its cursor (the pass was not
//! fully durable); a collision-skip alone does NOT block the cursor
//! (a deliberate, successful business outcome, not a failure). A
//! source whose pass is malformed-nonzero and zero-persisted --
//! wholly-unproductive, no `Change`/`Task` reached any store --
//! likewise withholds its cursor (s23 `durable-import-diagnostics`),
//! reusing the SAME `malformed_zero_persisted` local that also drives
//! `PlansOutcome::non_clean_sources`/s18's unconditional stderr WARN:
//! every subsequent run against an unchanged, still-broken source
//! re-scans, re-parses, and re-warns until the source becomes clean or
//! partially successful, at which point a fresh cursor is finally
//! earned and the source goes quiet again -- no new `SourceCursor`
//! field, no persisted marker (design.md rejected that shape).
//!
//! # Never an authority (design R1)
//! This module (and `canon-ingest`'s plan family) carries zero
//! reference to `canon-gate`/`canon-learn`; imported `Change`/`Task`
//! rows are ordinary records indistinguishable to any reader except by
//! their fixed per-dialect actor provenance
//! (`canon-plan-import-<dialect>`, set by the adapter, never here).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use canon_ingest::plan_adapter::{MalformedEntry, PlanParseOutcome, PlanSourceConfig};
use canon_ingest::plan_adapters::canon::{LeftBrief, left_to_external_plans};
use canon_ingest::plan_registry;
use canon_model::envelope::{CanonRecord, RecordKind};
use canon_model::ids::{ChangeId, SubjectId};
use canon_model::records::{Change, Task};
use canon_store::cursor::{CursorStore, SourceCursor, file_digest};
use canon_store::store::Store;
use canon_store::tier::StoreError;
use schemars::JsonSchema;
use serde::Serialize;

use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::stores::StoreCliError;

#[derive(Debug, thiserror::Error)]
pub enum PlansError {
    /// A malformed `plans:` config, an unregistered dialect id, a
    /// `--dialect`/`--source` given without its pair, or a configured
    /// source root that does not exist — an operator error, always
    /// caught BEFORE any scan (spec "Malformed plan sources fail soft
    /// per construct, loud per configuration").
    #[error("{0}")]
    Config(String),
    /// canon.yaml is there and cannot be read: the system refused it, failed it in a way a repeat can pass, or it is no UTF-8 file. Only a
    /// canon.yaml that is not there is the first-run state with no plan sources; answering zero sources for any other read would hide a `plans:`
    /// section that is there. [`PlansError::cli_error`] tells the causes apart.
    #[error("cannot read `{path}`: {source}")]
    CanonYamlRead {
        path: String,
        source: std::io::Error,
    },
    #[error(transparent)]
    Open(#[from] StoreCliError),
    #[error(transparent)]
    Store(#[from] StoreError),
    /// A store the import writes cannot be written, known before anything was
    /// changed (`WRITE_DENIED` or `WRITE_INVALID`).
    #[error("{}", .0.message())]
    Unavailable(crate::cli_error::CliError),
    /// A source yields nothing usable: it holds malformed constructs and not one that parses. Known before anything is persisted
    /// (`INGEST_SOURCE_INVALID`, exit 2): one message per malformed construct, in the order of the sources.
    #[error("a plan source is malformed and yields nothing usable: {}", .0.join("; "))]
    SourcesInvalid(Vec<String>),
    /// `canon.yaml` `plans.sources[index]` names a plan dialect canon removed (0.54, [`crate::removed_028::PLAN_DIALECT`]). Refused
    /// where the sources are read, before the registry is asked, whatever else the section holds; the entry holds no value this
    /// message repeats.
    #[error("canon.yaml `plans.sources[{index}]` names the `{dialect}` plan dialect, which canon 0.54 removed. Remove that entry from `plans.sources` and keep the `{dialect}/` directory as history; canon reads nothing under it.{here}", dialect = crate::removed_028::PLAN_DIALECT, here = crate::served::within("canon.yaml"))]
    DialectRemoved { index: usize },
}

impl PlansError {
    /// The refusal for a canon.yaml the plan corpus could not read (`PLAN_CORPUS_UNAVAILABLE`, `CONFIG_DENIED`, `CONFIG_INVALID`), the same
    /// one for every command that reads the corpus (`runs create --task`, `evidence add --task`, `tasks done`, `ingest-plans`); `None` for any other
    /// failure, which each command answers with its own code.
    pub(crate) fn cli_error(&self) -> Option<crate::cli_error::CliError> {
        match self {
            Self::CanonYamlRead { source, .. } => Some(crate::read_cause::plan_canon_yaml_error(
                source,
                self.to_string(),
            )),
            Self::Open(error) => Some(crate::read_cause::store_cli_error(error)),
            Self::DialectRemoved { .. } => Some(
                crate::cli_error::refused("CONFIG_INVALID", self.to_string())
                    .reason("PLANS")
                    .expected(registered_dialect_ids())
                    .hint(atip::Hint::text(
                        "remove that entry from `plans.sources` and keep the directory it names as history; canon reads nothing under it",
                    )),
            ),
            _ => None,
        }
    }
}

/// One resolved `(dialect, root)` source, from EITHER `canon.yaml`
/// `plans.sources[]` or the `--dialect`/`--source` one-shot override —
/// the driver treats both identically from here on. `pub(crate)`
/// accessors let `crate::gate` (s35 `gate-plan-dialect-seam`) resolve a
/// `canon tasks done` flip through the SAME configured plan sources
/// `canon ingest-plans` reads, rather than a second hardcoded path.
pub(crate) struct PlanSource {
    pub(crate) dialect: String,
    pub(crate) root: PathBuf,
}

impl PlanSource {
    /// Canon's own `.canon/changes/` source (module doc), when that
    /// directory exists.
    fn native(repo: &Path) -> Option<Self> {
        let root = repo.join(canon_model::paths::CHANGES_DIR);
        root.is_dir().then(|| PlanSource {
            dialect: canon_ingest::NATIVE_DIALECT.to_string(),
            root,
        })
    }

    pub(crate) fn dialect(&self) -> &str {
        &self.dialect
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// This source's adapter: the native `canon` dialect's, or a
    /// registered one. `None` only for an unregistered dialect id, which
    /// [`load_plan_sources_from_config`] and [`resolve_sources`] refuse
    /// before any source is built.
    pub(crate) fn entry(&self) -> Option<&'static plan_registry::PlanAdapterEntry> {
        if self.dialect == canon_ingest::NATIVE_DIALECT {
            return Some(canon_ingest::native_plan_adapter());
        }
        plan_registry::find(&self.dialect)
    }

    /// The folder to read this source from: its own, or, where a commit is named (a server has none of the product's
    /// files), a copy of that commit's. `None` when that commit has no such folder: what lies on the disk is not its plan.
    /// A folder among the records or outside the repository is in no commit of the product, and is read from the disk.
    pub(crate) fn read_root(&self, repo: &Path) -> Option<ReadRoot> {
        let of_the_product = self
            .root
            .strip_prefix(repo)
            .ok()
            .map(|root| {
                let named = root.components().filter(|part| *part != Component::CurDir);
                named.collect::<PathBuf>()
            })
            .filter(|root| {
                !root.starts_with(canon_model::paths::CANON_DIR)
                    && !root.components().any(|part| part == Component::ParentDir)
            });
        match (canon_store::code_commit::named(), of_the_product) {
            (Some(_), Some(root)) => {
                crate::git_rev::committed_dir(repo, &root).map(ReadRoot::Committed)
            }
            _ => Some(ReadRoot::Disk(self.root.clone())),
        }
    }
}

/// Where a plan source is read ([`PlanSource::read_root`]); a commit's copy is removed when this is dropped.
#[derive(Debug)]
pub(crate) enum ReadRoot {
    Disk(PathBuf),
    Committed(crate::git_rev::ExportedDir),
}

impl ReadRoot {
    pub(crate) fn path(&self) -> &Path {
        match self {
            Self::Disk(root) => root,
            Self::Committed(copy) => copy.path(),
        }
    }
}

/// One configured source's contribution to a pass (human + `--json`
/// output, task 3.5: "per-source counts + drop diagnostics + malformed
/// tallies").
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanSourceSummary {
    pub dialect: String,
    pub root: String,
    /// `true` iff the S3-generalized watermark gate skipped this
    /// source wholesale (byte-identical to its cursor) — every other
    /// field is `0`/empty in that case.
    pub skipped_unchanged: bool,
    pub changes_parsed: usize,
    pub tasks_parsed: usize,
    pub changes_persisted: usize,
    pub tasks_persisted: usize,
    /// Degraded to the `unwritten` seam (a routed tier unreachable/
    /// unrouted) — the bodies themselves are in
    /// [`PlansOutcome::unwritten_changes`]/`unwritten_tasks`.
    pub changes_unwritten: usize,
    pub tasks_unwritten: usize,
    /// `change_id`s this source lost to an EARLIER-configured source
    /// this pass (design D8) — that `Change` and every `Task` under it
    /// were skipped entirely, never persisted.
    pub duplicate_change_id: usize,
    /// Per-construct NAMED unmapped-drop counts straight from the
    /// adapter's [`PlanParseOutcome`] (design D3).
    pub unmapped: BTreeMap<String, usize>,
    /// Structurally-broken constructs the adapter itself skipped
    /// (design D3) — distinct from `duplicate_change_id`, which this
    /// driver (not the adapter) detects. Each one NAMED by path +
    /// reason [+ hint] (s18 `loud-plan-import-diagnostics` spec) —
    /// `.len()` is the scalar tally a caller that only needs the count
    /// reaches for.
    pub malformed: Vec<MalformedEntry>,
    /// `true` iff this source's watermark cursor was refreshed this
    /// pass — `false` for a skipped-unchanged source (nothing to
    /// refresh) AND for a (re-)parsed source with any unwritten
    /// candidate (the pass was not fully durable).
    pub cursor_advanced: bool,
}

/// One configured source this pass found `malformed > 0` AND persisted
/// ZERO records for (`changes_persisted == 0 && tasks_persisted == 0`)
/// — s18 `loud-plan-import-diagnostics` spec's "A malformed-nonzero,
/// zero-persisted source makes canon ingest-plans non-clean at the
/// process level". Never flagged for a legitimately empty/fresh source
/// (`malformed == 0`) or a partial success (`persisted > 0`) — see
/// [`run`]'s own flagging logic.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NonCleanSource {
    pub dialect: String,
    pub root: String,
    pub malformed: usize,
}

/// One `canon ingest-plans` pass's outcome.
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlansOutcome {
    /// A `--dry-run` preview: nothing was persisted and no cursor moved;
    /// the `*Persisted` counts are what a real pass would persist.
    pub dry_run: bool,
    pub sources: Vec<PlanSourceSummary>,
    pub changes_persisted: usize,
    pub tasks_persisted: usize,
    pub duplicate_change_id: usize,
    /// Every `Change`/`Task` a routed-but-unreachable (or wholly
    /// unrouted) tier could not accept this pass — printed, never
    /// silently dropped, never fatal to a sibling record whose tier
    /// write already succeeded (spec "An unreachable pg tier degrades
    /// to the unwritten seam").
    pub unwritten_changes: Vec<Change>,
    pub unwritten_tasks: Vec<Task>,
    /// Every source this pass flagged non-clean (s18 spec): [`run`] refuses before it persists anything when this is non-empty
    /// (`PlansError::SourcesInvalid`), so it is a refusal's cause and never part of a report.
    #[serde(skip)]
    pub non_clean_sources: Vec<NonCleanSource>,
    /// The briefs of `.canon/changes` this pass did not read as changes (0.69): the `Source:` line of each points at an external
    /// plan. Named on every pass, one that skipped the unchanged source too; absent when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_to_external_plans: Vec<LeftBrief>,
    /// Where the progress records go (0.30): the progress store's location; absent on a `--dry-run` or with no progress store.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_store: Option<String>,
}

impl Report for PlansOutcome {
    /// 2.0 (0.51): the store member is `progressStore`. 2.1 (0.69): `leftToExternalPlans`.
    const SCHEMA_VERSION: &'static str = "2.1";
}

/// One `scan(digest) -> gate -> parse -> collision-filter -> persist`
/// pass over every configured plan source, in config/one-shot order
/// (module doc).
fn run_pass(
    repo: &Path,
    dialect: Option<&str>,
    source: Option<&Path>,
    dry_run: bool,
) -> Result<PlansOutcome, PlansError> {
    run_pass_for(repo, dialect, source, dry_run, !dry_run, false)
}

/// [`run_pass`], with `will_write` saying whether the import this pass previews goes on to persist: a preview that will be followed by a write takes the
/// stores' writability check first, so a refusal does not even open the progress db.
///
/// `judge_only` reads and parses the sources without opening any store: the sources are judged before a store (the progress db is created
/// as it opens) is touched, so a refusal leaves the tree as it was. Every admitted candidate then counts as persisted, which is what a
/// preview of a writable store answers.
fn run_pass_for(
    repo: &Path,
    dialect: Option<&str>,
    source: Option<&Path>,
    dry_run: bool,
    will_write: bool,
    judge_only: bool,
) -> Result<PlansOutcome, PlansError> {
    let repo = resolve_repo_root(repo);
    let canon_yaml_path = repo.join("canon.yaml");

    let sources = resolve_sources(&repo, &canon_yaml_path, dialect, source)?;
    if sources.is_empty() {
        // Absent `plans:` (config-driven path only — the one-shot pair
        // always yields exactly one source) — a clean, explicit
        // no-op; never a hardcoded default root (task 3.2).
        return Ok(PlansOutcome {
            dry_run,
            ..PlansOutcome::default()
        });
    }
    validate_source_roots(&sources)?;

    // Opening the store attaches the progress db (creating it), and an import persists changes and tasks: the stores they land in must take a write before the store is opened, so a refusal changes nothing.
    if will_write {
        crate::write_mode::check_kinds_writable(
            &canon_yaml_path,
            &[RecordKind::Change, RecordKind::Task],
        )
        .map_err(PlansError::Unavailable)?;
    }
    let (store, git_root) = if judge_only {
        (None, checked_ledger_root(&repo, &canon_yaml_path)?)
    } else {
        let (store, git_root) = open_store(&repo, &canon_yaml_path)?;
        (Some(store), git_root)
    };

    // F2 / design note: the digest below must never include this
    // driver's OWN repo-local write surface (the git ledger root, the
    // `.canon/ingest` cursor tree) — computed ONCE per run, as an
    // absolute/canonicalized dir per [`canonicalize_or`], so the
    // per-file exclusion check is a real-filesystem `starts_with`,
    // never a text-level "any path segment named canon" match. A
    // no-op whenever a dialect's input set (the common case) never
    // nests either dir.
    let excluded_dirs: Vec<PathBuf> = vec![
        canonicalize_or(&git_root),
        canonicalize_or(&repo.join(".canon/ingest")),
    ];

    let cursors = CursorStore::open(repo.join(".canon/ingest/cursors"));

    let mut outcome = PlansOutcome {
        dry_run,
        ..PlansOutcome::default()
    };
    let mut seen_change_ids: BTreeSet<ChangeId> = BTreeSet::new();
    let mut pending_cursors: Vec<SourceCursor> = Vec::new();
    let mut adoptions = Adoptions::default();

    // The pass that only judges the sources reports nothing.
    if !judge_only
        && let Some(native) = sources
            .iter()
            .find(|src| src.dialect == canon_ingest::NATIVE_DIALECT)
    {
        outcome.left_to_external_plans = left_to_external_plans(&native.root);
    }

    for src in &sources {
        // Validated at `resolve_sources`/`load_plan_sources_from_config`
        // time — every `src.dialect` is a registered id by construction.
        let entry = src.entry().expect("dialect validated before the scan loop");
        let cursor_id =
            plan_source_cursor_id(&src.dialect, entry.adapter.parse_version(), &src.root);
        let handle = entry.adapter.resolve_source(&PlanSourceConfig {
            root: Some(src.root.clone()),
        });

        // The dialect's own input set (`PlanAdapter::source_files`),
        // never a walk of the whole root (module doc).
        let files: Vec<PathBuf> = handle
            .as_ref()
            .map_or_default(|h| entry.adapter.source_files(h))
            .into_iter()
            .filter(|path| {
                !excluded_dirs
                    .iter()
                    .any(|dir| canonicalize_or(path).starts_with(dir))
            })
            .collect();
        let mut present_digests: BTreeMap<String, String> = BTreeMap::new();
        let mut readable: Vec<(PathBuf, i64, u64, String)> = Vec::new();
        let mut read_errors = 0usize;
        for path in &files {
            match std::fs::read(path) {
                Ok(bytes) => {
                    let digest = file_digest(&bytes);
                    let (mtime_ms, size) = file_stat(path);
                    present_digests.insert(path.to_string_lossy().into_owned(), digest.clone());
                    readable.push((path.clone(), mtime_ms, size, digest));
                }
                Err(_) => read_errors += 1,
            }
        }

        let cursor = cursors.read(&cursor_id);
        let unchanged = read_errors == 0
            && cursor
                .as_ref()
                .is_some_and(|c| c.source_unchanged(&present_digests));

        if unchanged {
            outcome.sources.push(PlanSourceSummary {
                dialect: src.dialect.clone(),
                root: src.root.display().to_string(),
                skipped_unchanged: true,
                changes_parsed: 0,
                tasks_parsed: 0,
                changes_persisted: 0,
                tasks_persisted: 0,
                changes_unwritten: 0,
                tasks_unwritten: 0,
                duplicate_change_id: 0,
                unmapped: BTreeMap::new(),
                malformed: Vec::new(),
                cursor_advanced: false,
            });
            continue;
        }

        let PlanParseOutcome {
            changes,
            tasks,
            unmapped,
            malformed,
        } = handle.map_or_default(|h| entry.adapter.parse(&h));
        let changes_parsed = changes.len();
        let tasks_parsed = tasks.len();

        // Design D8's first-source-wins rule, applied by the ONE
        // shared decision `crate::dispatch`'s `--task` admission also
        // calls ([`admit_source_candidates`], extracted in s41
        // (`review-hardening`)) — never a second local copy of it.
        let SourceAdmission {
            changes: accepted_changes,
            tasks: accepted_tasks,
            duplicate_change_ids,
        } = admit_source_candidates(&mut seen_change_ids, changes, tasks);
        let duplicate_change_id = duplicate_change_ids.len();

        let Persisted {
            changes_persisted,
            changes_unwritten,
            tasks_persisted,
            tasks_unwritten,
        } = match &store {
            Some(store) => persist_candidates(
                store,
                &mut adoptions,
                accepted_changes,
                accepted_tasks,
                &mut outcome,
                dry_run,
            )?,
            None => Persisted {
                changes_persisted: accepted_changes.len(),
                changes_unwritten: 0,
                tasks_persisted: accepted_tasks.len(),
                tasks_unwritten: 0,
            },
        };

        // s23 durable-import-diagnostics: a malformed-nonzero,
        // zero-persisted pass produced no durable evidence at all --
        // ONE shared local, read by both the cursor-eligibility check
        // below AND the non-clean-source flag further down, so the
        // two never independently drift (design.md R2).
        let malformed_zero_persisted =
            !malformed.is_empty() && changes_persisted == 0 && tasks_persisted == 0;

        // Cursor advances ONLY when this source's pass was fully
        // durable (task 3.4/spec) — a collision-skip alone never
        // blocks it (a deliberate, successful outcome, not a failure).
        let fully_durable =
            changes_unwritten == 0 && tasks_unwritten == 0 && !malformed_zero_persisted;
        if fully_durable && !dry_run {
            let mut fresh = SourceCursor::empty(cursor_id);
            for (path, mtime_ms, size, digest) in &readable {
                fresh.record(path, *mtime_ms, *size, digest.clone());
            }
            fresh.refresh_summary();
            pending_cursors.push(fresh);
        }

        outcome.changes_persisted += changes_persisted;
        outcome.tasks_persisted += tasks_persisted;
        outcome.duplicate_change_id += duplicate_change_id;

        // s18 `loud-plan-import-diagnostics` spec: "A malformed-nonzero,
        // zero-persisted source makes canon ingest-plans non-clean at
        // the process level" -- a source with SOME malformed dirs but
        // ANY persisted record stays clean (partial success is not the
        // targeted near-miss); a legitimately empty source
        // (`malformed` empty) is never flagged. Reads the shared
        // `malformed_zero_persisted` local above (s23 design.md R2).
        if malformed_zero_persisted {
            outcome.non_clean_sources.push(NonCleanSource {
                dialect: src.dialect.clone(),
                root: src.root.display().to_string(),
                malformed: malformed.len(),
            });
        }

        outcome.sources.push(PlanSourceSummary {
            dialect: src.dialect.clone(),
            root: src.root.display().to_string(),
            skipped_unchanged: false,
            changes_parsed,
            tasks_parsed,
            changes_persisted,
            tasks_persisted,
            changes_unwritten,
            tasks_unwritten,
            duplicate_change_id,
            unmapped,
            malformed,
            cursor_advanced: fully_durable && !dry_run,
        });
    }

    // Durable-write succeeded for these sources: advance their
    // cursors. Best-effort — a cursor
    // write failure only costs a re-parse next pass, never the
    // records this pass already persisted.
    for cursor in pending_cursors {
        let _ = cursors.write(&cursor);
    }

    Ok(outcome)
}

/// One `canon ingest-plans` pass ([`run_pass`]); a pass in which every source
/// was already imported (skipped unchanged, or persisting nothing) and nothing
/// was left unwritten is marked unchanged ([`crate::json_out::mark_unchanged`]).
pub fn run(
    repo: &Path,
    dialect: Option<&str>,
    source: Option<&Path>,
    dry_run: bool,
) -> Result<PlansOutcome, PlansError> {
    // A source that yields nothing usable is a refusal, and a refusal changes nothing (spec 8.3, 11.2): the sources are judged by a
    // preview pass before the first record is persisted.
    if !dry_run {
        refuse_unusable_sources(&run_pass_for(repo, dialect, source, true, true, true)?)?;
    }
    let outcome = run_pass(repo, dialect, source, dry_run)?;
    refuse_unusable_sources(&outcome)?;
    let nothing_new = outcome.unwritten_changes.is_empty()
        && outcome.unwritten_tasks.is_empty()
        && outcome.non_clean_sources.is_empty()
        && outcome.sources.iter().all(|src| {
            src.skipped_unchanged || (src.changes_persisted == 0 && src.tasks_persisted == 0)
        });
    if nothing_new {
        crate::json_out::mark_unchanged();
    }
    Ok(outcome)
}

/// `PlansError::SourcesInvalid` for the sources `outcome` flagged non-clean: a source with malformed constructs and not one usable.
fn refuse_unusable_sources(outcome: &PlansOutcome) -> Result<(), PlansError> {
    if outcome.non_clean_sources.is_empty() {
        return Ok(());
    }
    let mut causes = Vec::new();
    for flagged in &outcome.non_clean_sources {
        let Some(source) = outcome
            .sources
            .iter()
            .find(|s| s.dialect == flagged.dialect && s.root == flagged.root)
        else {
            continue;
        };
        for entry in &source.malformed {
            let hint = entry
                .hint
                .as_deref()
                .map_or_default(|hint| format!(" ({hint})"));
            causes.push(format!(
                "{} source `{}`: `{}` is malformed ({}){hint}",
                flagged.dialect, flagged.root, entry.path, entry.reason
            ));
        }
    }
    if causes.is_empty() {
        causes.push("a plan source holds malformed constructs and none that parses".to_string());
    }
    Err(PlansError::SourcesInvalid(causes))
}

/// The ledger root: the importer's own write surface [`run`] excludes from its digest. `canon.yaml`'s `storage:` setting is checked, so a
/// removed placement key refuses the import before anything is touched; no store is built, so nothing is created.
fn checked_ledger_root(repo: &Path, canon_yaml_path: &Path) -> Result<PathBuf, PlansError> {
    if canon_yaml_has_text(canon_yaml_path) {
        crate::stores::read_storage(canon_yaml_path)?;
    }
    Ok(repo.join(canon_store::storage::LEDGER_ROOT))
}

/// Whether `canon.yaml` is there and holds more than blanks: a missing or empty file is the first-run state, which stores to the defaults.
fn canon_yaml_has_text(canon_yaml_path: &Path) -> bool {
    !std::fs::read_to_string(canon_yaml_path)
        .unwrap_or_default()
        .trim()
        .is_empty()
}

/// The store an import persists through, plus the ledger root.
fn open_store(repo: &Path, canon_yaml_path: &Path) -> Result<(Store, PathBuf), PlansError> {
    let store = if canon_yaml_has_text(canon_yaml_path) {
        crate::stores::open_store(canon_yaml_path)?
    } else {
        Store::new(repo, false)
    };
    Ok((store, repo.join(canon_store::storage::LEDGER_ROOT)))
}

/// One source's persisted/unwritten tallies.
#[expect(
    clippy::struct_field_names,
    reason = "each field pairs a persisted count with its unwritten count"
)]
struct Persisted {
    changes_persisted: usize,
    changes_unwritten: usize,
    tasks_persisted: usize,
    tasks_unwritten: usize,
}

/// Persist admitted candidates (module doc "Persistence + the
/// `unwritten` seam"), each `Change` first carrying its adoption
/// ([`Adoptions::carry`]). Unwritten bodies land in `outcome`.
fn persist_candidates(
    store: &Store,
    adoptions: &mut Adoptions,
    changes: Vec<Change>,
    tasks: Vec<Task>,
    outcome: &mut PlansOutcome,
    dry_run: bool,
) -> Result<Persisted, PlansError> {
    let mut persisted = Persisted {
        changes_persisted: 0,
        changes_unwritten: 0,
        tasks_persisted: 0,
        tasks_unwritten: 0,
    };
    for mut change in changes {
        adoptions.carry(store, &mut change)?;
        match persist_or_unwritten(store, change, dry_run)? {
            None => persisted.changes_persisted += 1,
            Some(unwritten) => {
                persisted.changes_unwritten += 1;
                outcome.unwritten_changes.push(unwritten);
            }
        }
    }
    for task in tasks {
        match persist_or_unwritten(store, task, dry_run)? {
            None => persisted.tasks_persisted += 1,
            Some(unwritten) => {
                persisted.tasks_unwritten += 1;
                outcome.unwritten_tasks.push(unwritten);
            }
        }
    }
    Ok(persisted)
}

/// The subjects each change was adopted into (`canon changes create`,
/// `canon subjects adopt`), read from the latest change records the
/// first time an import has a change to persist (0.14 acceptance rerun
/// G9). A plan document never names its subjects, so without this every
/// re-import (a `canon tasks done` flip, a ticked checkbox) appended a
/// newer change version with no subject that superseded the adoption in
/// every folded read.
#[derive(Default)]
struct Adoptions(Option<BTreeMap<ChangeId, Vec<SubjectId>>>);

impl Adoptions {
    /// Give `change` the subjects its latest stored version carries, when
    /// the plan source named none. A latest version written before 0.18
    /// carries one `subject_id`, read as a one-element list by the model.
    /// A change store this run cannot reach reads as no adoptions: the change
    /// itself then degrades to the `unwritten` seam at persist
    /// time, so nothing is lost.
    fn carry(&mut self, store: &Store, change: &mut Change) -> Result<(), PlansError> {
        if !change.subject_ids.is_empty() {
            return Ok(());
        }
        if self.0.is_none() {
            let latest = match crate::subject::latest_records(store, RecordKind::Change) {
                Ok(records) => records,
                Err(StoreError::StoreUnavailable { .. }) => Vec::new(),
                Err(err) => return Err(PlansError::Store(err)),
            };
            let adopted = latest
                .into_iter()
                .filter_map(|raw| serde_json::from_value::<Change>(raw.0).ok())
                .filter(|stored| !stored.subject_ids.is_empty())
                .map(|stored| (stored.change_id, stored.subject_ids))
                .collect();
            self.0 = Some(adopted);
        }
        change.subject_ids = self
            .0
            .as_ref()
            .and_then(|adopted| adopted.get(&change.change_id))
            .cloned()
            .unwrap_or_default();
        Ok(())
    }
}

/// What [`refresh_change`] found for its change across the configured
/// sources.
pub(crate) struct ChangeRefresh {
    /// `Change` candidates parsed for the id (`0`: no source holds it).
    pub(crate) changes_parsed: usize,
    /// Constructs the adapters skipped while reading it.
    pub(crate) malformed: usize,
}

/// Re-import ONE change, `change_id`, from the configured plan sources:
/// `canon tasks done`'s refresh after a flip (0.14 D5). Each source in
/// config order reads only that change ([`PlanAdapter::parse_change`]),
/// the first source carrying it owns it ([`admit_source_candidates`],
/// exactly as in [`run`]), and its candidates persist exactly as [`run`]
/// persists them, adoption included. No source is digested and no
/// cursor moves: the next `canon ingest-plans` re-reads the edited
/// source and finds these records already written.
///
/// [`PlanAdapter::parse_change`]: canon_ingest::PlanAdapter::parse_change
pub(crate) fn refresh_change(
    repo: &Path,
    change_id: &ChangeId,
) -> Result<ChangeRefresh, PlansError> {
    let repo = resolve_repo_root(repo);
    let sources = load_plan_sources_from_config(&repo.join("canon.yaml"), &repo)?;
    let (store, _) = open_store(&repo, &repo.join("canon.yaml"))?;
    let mut adoptions = Adoptions::default();
    let mut seen_change_ids: BTreeSet<ChangeId> = BTreeSet::new();
    let mut unwritten = PlansOutcome::default();
    let mut refresh = ChangeRefresh {
        changes_parsed: 0,
        malformed: 0,
    };
    for src in &sources {
        let entry = src.entry().ok_or_else(|| {
            PlansError::Config(format!(
                "`{}` is not a registered plan dialect",
                src.dialect
            ))
        })?;
        let Some(handle) = entry.adapter.resolve_source(&PlanSourceConfig {
            root: Some(src.root.clone()),
        }) else {
            continue;
        };
        let PlanParseOutcome {
            changes,
            tasks,
            malformed,
            ..
        } = entry.adapter.parse_change(&handle, change_id);
        refresh.changes_parsed += changes.len();
        refresh.malformed += malformed.len();
        let admitted = admit_source_candidates(&mut seen_change_ids, changes, tasks);
        persist_candidates(
            &store,
            &mut adoptions,
            admitted.changes,
            admitted.tasks,
            &mut unwritten,
            false,
        )?;
    }
    Ok(refresh)
}

/// One plan source's [`admit_source_candidates`] verdict. Named, not a
/// positional `(Vec<Change>, Vec<Task>, BTreeSet<ChangeId>)` triple:
/// two of the three are same-shaped collections whose swap at a call
/// site would compile and silently persist the wrong half.
#[derive(Debug)]
pub(crate) struct SourceAdmission {
    /// The `Change`s this source is the FIRST to carry — exactly the
    /// ones an import pass offers to a tier.
    pub(crate) changes: Vec<Change>,
    /// The `Task`s that survive the rule — exactly the ones an import
    /// pass offers to a tier, and therefore exactly the ids a
    /// `Run.task_id` binding may name (`crate::dispatch`).
    pub(crate) tasks: Vec<Task>,
    /// The `change_id`s this source re-declared after an
    /// earlier-configured source already owned them, deduplicated (one
    /// source may repeat an id across documents) — the
    /// [`PlanSourceSummary::duplicate_change_id`] diagnostic's count.
    pub(crate) duplicate_change_ids: BTreeSet<ChangeId>,
}

/// Design D8's cross-source `change_id` admission (module doc), for ONE
/// source's parsed candidates: the first configured occurrence of a
/// `change_id` owns it for the whole pass, and every later occurrence
/// is skipped — its `Change` AND every `Task` sitting under that
/// `change_id`.
///
/// # Why this is a shared function and not an inline loop
/// s41 (`review-hardening`): this rule had a SECOND, laxer copy.
/// `crate::dispatch`'s `--task` validation admitted a row as soon as
/// ANY configured source parsed it, so a row under a later duplicate
/// of a change id — a row this driver drops on the floor and never
/// persists — was written into a dispatched `Run.task_id` as precisely
/// the dangling edge s40 exists to refuse. A `--task` is bindable IFF
/// `canon ingest-plans` would persist that task, so both callers must
/// decide by the same predicate; two copies of an admission rule is
/// how that defect arose in the first place.
///
/// # Contract
/// `seen_change_ids` is the PASS-WIDE accumulator, threaded across
/// sources in strict config order by the caller — order is the rule
/// here, so this is deliberately not commutative — and is extended with
/// every `change_id` this source is the first to carry.
///
/// A `Task` whose `change_id` NO source produced a `Change` for is
/// never skipped: only an id observed twice as a `Change` can enter
/// [`SourceAdmission::duplicate_change_ids`]. Ownership keys on the
/// change document, and a change id with no earlier owner has nothing
/// to lose to.
pub(crate) fn admit_source_candidates(
    seen_change_ids: &mut BTreeSet<ChangeId>,
    changes: Vec<Change>,
    tasks: Vec<Task>,
) -> SourceAdmission {
    let mut duplicate_change_ids: BTreeSet<ChangeId> = BTreeSet::new();
    let mut accepted_changes = Vec::with_capacity(changes.len());
    for change in changes {
        if seen_change_ids.contains(&change.change_id) {
            duplicate_change_ids.insert(change.change_id);
        } else {
            seen_change_ids.insert(change.change_id.clone());
            accepted_changes.push(change);
        }
    }
    // Filtered only AFTER the whole change list is classified: a
    // source's tasks may precede the duplicate `Change` that disowns
    // them, so a streaming filter would admit half of them by ordering
    // accident.
    let accepted_tasks: Vec<Task> = tasks
        .into_iter()
        .filter(|t| !duplicate_change_ids.contains(&t.task_id.change_id()))
        .collect();
    SourceAdmission {
        changes: accepted_changes,
        tasks: accepted_tasks,
        duplicate_change_ids,
    }
}

/// `(--dialect, --source)` one-shot override (design D2, task 3.3) or
/// `canon.yaml` `plans:` (task 3.2) — never both attempted, never a
/// silent fallback between them.
fn resolve_sources(
    repo: &Path,
    canon_yaml_path: &Path,
    dialect: Option<&str>,
    source: Option<&Path>,
) -> Result<Vec<PlanSource>, PlansError> {
    match (dialect, source) {
        (Some(d), Some(s)) => {
            ensure_dialect_registered(d)?;
            Ok(vec![PlanSource { dialect: d.to_string(), root: s.to_path_buf() }])
        }
        (Some(_), None) | (None, Some(_)) => Err(PlansError::Config(
            "`--dialect` and `--plan-source` must be given together (a one-shot plan-import override needs both; give neither for the config-driven canon.yaml `plans:` scan)".to_string(),
        )),
        (None, None) => load_plan_sources_from_config(canon_yaml_path, repo),
    }
}

fn ensure_dialect_registered(dialect: &str) -> Result<(), PlansError> {
    if plan_registry::find(dialect).is_some() {
        return Ok(());
    }
    Err(PlansError::Config(format!(
        "`{dialect}` is not a registered plan dialect (registered: {}); fix the dialect id",
        registered_dialect_ids().join(", ")
    )))
}

pub(crate) fn registered_dialect_ids() -> Vec<&'static str> {
    let mut ids: Vec<&str> = plan_registry::registry()
        .iter()
        .map(canon_ingest::PlanAdapterEntry::dialect_id)
        .collect();
    ids.sort_unstable();
    ids
}

/// Every plan source the config-driven readers read: canon's own
/// `.canon/changes/` first when it exists (module doc), then
/// `canon.yaml`'s `plans.sources` ([`configured_plan_sources`]).
pub(crate) fn load_plan_sources_from_config(
    canon_yaml_path: &Path,
    repo: &Path,
) -> Result<Vec<PlanSource>, PlansError> {
    let configured = configured_plan_sources(canon_yaml_path, repo)?;
    Ok(PlanSource::native(repo)
        .into_iter()
        .chain(configured)
        .collect())
}

/// The change ids and the task ids the plan sources declare right now
/// (canon's own `.canon/changes/`, then `canon.yaml`'s `plans.sources`), read
/// from the plan documents themselves and not from any stored record: what
/// `canon query` and `canon status` hold a finding's or an evidence record's
/// `change_id` and `task_id` against (0.30 `record-links`).
pub(crate) fn declared_ids(
    repo: &Path,
) -> Result<(BTreeSet<String>, BTreeSet<String>), PlansError> {
    let mut changes = BTreeSet::new();
    let mut tasks = BTreeSet::new();
    for source in load_plan_sources_from_config(&repo.join("canon.yaml"), repo)? {
        let Some(entry) = source.entry() else {
            continue;
        };
        let Some(root) = source.read_root(repo) else {
            continue;
        };
        let Some(handle) = entry.adapter.resolve_source(&PlanSourceConfig {
            root: Some(root.path().to_path_buf()),
        }) else {
            continue;
        };
        let PlanParseOutcome {
            changes: parsed_changes,
            tasks: parsed_tasks,
            ..
        } = entry.adapter.parse(&handle);
        changes.extend(
            parsed_changes
                .iter()
                .map(|change| change.change_id.to_string()),
        );
        tasks.extend(parsed_tasks.iter().map(|task| task.task_id.to_string()));
    }
    Ok((changes, tasks))
}

/// Parse `canon.yaml`'s `plans:` section (task 3.2; see module doc for
/// the fail-soft-on-absent vs fail-loud-on-present split).
fn configured_plan_sources(
    canon_yaml_path: &Path,
    repo: &Path,
) -> Result<Vec<PlanSource>, PlansError> {
    // A canon.yaml that is not there: fail-soft (no config at all is a
    // legitimate first-run state) -- zero sources, same as an absent
    // `plans:` section. Any other failure of the read (the system refused
    // it, failed it for a repeat to pass, a directory or not UTF-8 text) is
    // not "no config": answering zero sources would hide a `plans:` section
    // that is there, so it is the error.
    let text = match canon_store::eio::read_to_string(canon_yaml_path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(PlansError::CanonYamlRead {
                path: canon_yaml_path.display().to_string(),
                source,
            });
        }
    };
    // A PRESENT but non-YAML canon.yaml fails LOUD -- a syntax typo in
    // a canon.yaml meant to set `plans.sources` must never silently
    // resolve to zero sources.
    let doc: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|e| PlansError::Config(format!("canon.yaml is not valid YAML (fail-loud so an intended `plans:` section is never silently dropped to zero sources): {e}")))?;
    let Some(plans_val) = doc.get("plans") else {
        // Absent `plans:` -- clean, explicit no-op (task 3.2).
        return Ok(Vec::new());
    };
    // PRESENT `plans:` -- strict from here on (the section type the canon.yaml schema is generated from).
    let raw: canon_model::files::canon_yaml::PlansSection = serde_yaml::from_value(plans_val.clone())
        .map_err(|e| PlansError::Config(format!("canon.yaml `plans:` section is malformed (fail-loud -- a silent fallback would scan zero sources while appearing configured): {e}")))?;

    let mut sources = Vec::with_capacity(raw.sources.len());
    for (i, s) in raw.sources.into_iter().enumerate() {
        if s.dialect == crate::removed_028::PLAN_DIALECT {
            return Err(PlansError::DialectRemoved { index: i });
        }
        if s.dialect == canon_ingest::NATIVE_DIALECT {
            return Err(PlansError::Config(format!(
                "canon.yaml `plans.sources[{i}]` names `{}`, canon's own plan source: `{}` is always read with no entry, and `plans.sources` lists only external plans; remove the entry{here}",
                s.dialect,
                canon_model::paths::CHANGES_DIR,
                here = crate::served::within("canon.yaml")
            )));
        }
        if plan_registry::find(&s.dialect).is_none() {
            return Err(PlansError::Config(format!(
                "canon.yaml `plans.sources[{i}]` names unregistered dialect `{}` (registered: {}); fix the dialect id or remove the entry{here}",
                s.dialect,
                registered_dialect_ids().join(", "),
                here = crate::served::within("canon.yaml")
            )));
        }
        let root = if s.root.is_absolute() {
            s.root
        } else {
            repo.join(&s.root)
        };
        sources.push(PlanSource {
            dialect: s.dialect,
            root,
        });
    }
    Ok(sources)
}

/// A malformed CONFIGURATION fails loud BEFORE any scan (spec
/// "Malformed plan sources fail soft per construct, loud per
/// configuration") -- a nonexistent source root is exactly that, never
/// a silent empty scan indistinguishable from an empty plan tree.
fn validate_source_roots(sources: &[PlanSource]) -> Result<(), PlansError> {
    for src in sources {
        if !src.root.exists() {
            return Err(PlansError::Config(format!(
                "plan source (dialect `{}`) root `{}` does not exist",
                src.dialect,
                src.root.display()
            )));
        }
    }
    Ok(())
}

/// One `SourceCursor` id per configured `(dialect, parse_version, root)`
/// source (task 3.4) -- `plan-<dialect>-v<parse_version>-<digest12>`,
/// where `<digest12>` is `canon_ingest::digest::content_digest` of
/// the root's own path string: two sources naming the same dialect at
/// DIFFERENT roots (or vice versa) never collide on one cursor file, and
/// the id stays a safe bare filename component regardless of what the
/// root path itself contains.
///
/// `parse_version` ([`canon_ingest::PlanAdapter::parse_version`]) joins
/// the identity because of what this cursor's gate actually compares
/// (`s38-evidence-bearing-memory`): per-file CONTENT digests. Those are
/// byte-stable by design — an unchanged plan re-imports idempotently —
/// which means a change to the PARSER is invisible to the gate and the
/// source is reported `skipped unchanged` even though its records would
/// now parse differently. Folding the dialect's parse generation into
/// the cursor ID rather than into its per-file digests is what makes a
/// bump behave EXACTLY like editing every file in the source: the
/// lookup finds no cursor at the new id at all, so every file is
/// re-read, re-parsed, and re-persisted, and the stale cursor is simply
/// orphaned rather than mutated.
fn plan_source_cursor_id(dialect: &str, parse_version: u32, root: &Path) -> String {
    let digest = canon_ingest::digest::content_digest(&serde_json::json!(root.to_string_lossy()));
    format!("plan-{dialect}-v{parse_version}-{digest}")
}

/// A file's `(mtime_ms, size)` for the cursor's informational summary
/// fields -- best-effort (the gate
/// itself decides on the content digest alone, never these).
fn file_stat(path: &Path) -> (i64, u64) {
    match std::fs::metadata(path) {
        Ok(meta) => {
            let mtime_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
            (mtime_ms, meta.len())
        }
        Err(_) => (0, 0),
    }
}

/// Canonicalize `path` (resolving symlinks/`.`/`..` so a
/// `starts_with` check against it is a real-filesystem comparison,
/// never a text-level one) when it exists; falls back to `path`
/// as-is when it doesn't (F2: this only ever happens for a tier this
/// run hasn't written anything to yet, so no scanned file can be
/// "under" it regardless).
fn canonicalize_or(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Persist one candidate through [`Store::persist`] --
/// connector-never-authority's ONE write path, never bypassed. `Ok(None)`
/// = durably persisted, OR an idempotent `StoreError::DuplicatePath`
/// no-op (an already-identical ledger resubmission -- mirrors
/// `crate::stores::persist_idempotent`'s established discipline).
/// `Ok(Some(record))` = the store cannot be opened
/// (`StoreUnavailable`) -- task 3.5's documented `unwritten` seam,
/// non-fatal; the caller reports the record and does not advance this
/// source's cursor. Any OTHER `StoreError` (Io/Json/Layout/…) is a
/// genuine failure and propagates.
fn persist_or_unwritten<T: CanonRecord>(
    store: &Store,
    record: T,
    dry_run: bool,
) -> Result<Option<T>, PlansError> {
    let written = if dry_run {
        store.check_persist::<T>()
    } else {
        store.persist(&record).map(drop)
    };
    match written {
        Ok(()) => Ok(None),
        Err(StoreError::DuplicatePath { .. }) => Ok(None),
        Err(StoreError::StoreUnavailable { .. }) => Ok(Some(record)),
        Err(err) => Err(PlansError::Store(err)),
    }
}

/// Human-readable run summary (task 3.5: "per-source counts + drop
/// diagnostics + malformed tallies").
pub fn format_human(outcome: &PlansOutcome) -> String {
    let mut out = String::new();
    if outcome.dry_run {
        out.push_str(
            "dry run: nothing is written; `persisted` counts what a real pass would persist\n",
        );
    }
    for src in &outcome.sources {
        if src.skipped_unchanged {
            out.push_str(&format!(
                "{} ({}): skipped unchanged (watermark)\n",
                src.dialect, src.root
            ));
            continue;
        }
        out.push_str(&format!(
            "{} ({}): {} change(s) parsed / {} persisted / {} unwritten; {} task(s) parsed / {} persisted / {} unwritten; {} duplicate-change-id; {} malformed\n",
            src.dialect,
            src.root,
            src.changes_parsed,
            src.changes_persisted,
            src.changes_unwritten,
            src.tasks_parsed,
            src.tasks_persisted,
            src.tasks_unwritten,
            src.duplicate_change_id,
            src.malformed.len(),
        ));
        for entry in &src.malformed {
            match &entry.hint {
                Some(hint) => out.push_str(&format!(
                    "  malformed ({}): {} — {hint}\n",
                    entry.path, entry.reason
                )),
                None => out.push_str(&format!("  malformed ({}): {}\n", entry.path, entry.reason)),
            }
        }
        for (construct, count) in &src.unmapped {
            out.push_str(&format!("  dropped ({construct}): {count}\n"));
        }
        if !src.cursor_advanced {
            out.push_str("  cursor NOT advanced (pass not fully durable)\n");
        }
    }
    for left in &outcome.left_to_external_plans {
        out.push_str(&format!(
            "left to an external plan: {} points at {}{}\n",
            left.brief,
            left.plan,
            if left.plan_exists {
                ""
            } else {
                ", where nothing is: correct its `Source:` line"
            }
        ));
    }
    out.push_str(&format!(
        "total: {} change(s) persisted, {} task(s) persisted, {} duplicate-change-id skipped\n",
        outcome.changes_persisted, outcome.tasks_persisted, outcome.duplicate_change_id
    ));
    if !outcome.unwritten_changes.is_empty() || !outcome.unwritten_tasks.is_empty() {
        out.push_str(&format!(
            "unwritten (store cannot be opened, non-fatal, cursor not advanced for the affected source): {} change(s), {} task(s); printing JSON below\n",
            outcome.unwritten_changes.len(),
            outcome.unwritten_tasks.len()
        ));
    }
    out
}

/// `--json`: the full structured outcome.
pub fn format_json(outcome: &PlansOutcome) -> String {
    serde_json::to_string_pretty(outcome).expect("PlansOutcome always serializes")
}

/// The documented `unwritten` seam's own body (module doc), printed by
/// default regardless of `--json` -- the
/// "the only copy of the normalized output must never be silently
/// discarded" fix (ReviewS3Full finding 4). `None` when nothing
/// degraded this pass.
pub fn format_unwritten_json(outcome: &PlansOutcome) -> Option<String> {
    if outcome.unwritten_changes.is_empty() && outcome.unwritten_tasks.is_empty() {
        return None;
    }
    #[derive(Serialize)]
    struct UnwrittenBody<'a> {
        changes: &'a [Change],
        tasks: &'a [Task],
    }
    let body = UnwrittenBody {
        changes: &outcome.unwritten_changes,
        tasks: &outcome.unwritten_tasks,
    };
    Some(serde_json::to_string_pretty(&body).expect("unwritten body always serializes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `s38-evidence-bearing-memory` fix: the cursor's own gate
    /// compares byte-stable per-file content digests, so a PARSER change
    /// is invisible to it. Folding the dialect's parse generation into
    /// the cursor ID is what forces a full re-parse — a bumped
    /// `parse_version` must land on a DIFFERENT id, so `cursors.read`
    /// finds nothing and every file is re-read.
    #[test]
    fn a_bumped_parse_version_yields_a_different_cursor_id_for_the_same_source() {
        let root = Path::new("/tmp/plans/superpowers");
        let before = plan_source_cursor_id("superpowers", 1, root);
        let after = plan_source_cursor_id("superpowers", 2, root);
        assert_ne!(
            before, after,
            "a parse-version bump must not reuse the prior cursor id, or the source is reported `skipped unchanged`"
        );
    }

    /// The pre-existing collision guarantee (task 3.4), unweakened by
    /// the added version segment: two roots under one dialect, and two
    /// dialects over one root, still never share a cursor file.
    #[test]
    fn cursor_ids_stay_distinct_per_dialect_and_per_root() {
        let one = plan_source_cursor_id("superpowers", 2, Path::new("/tmp/plans/a"));
        let other_root = plan_source_cursor_id("superpowers", 2, Path::new("/tmp/plans/b"));
        let other_dialect = plan_source_cursor_id("canon", 2, Path::new("/tmp/plans/a"));
        assert_ne!(one, other_root);
        assert_ne!(one, other_dialect);
    }

    /// A cursor id is used as a bare filename component
    /// ([`plan_source_cursor_id`]'s own contract), so the version
    /// segment must not introduce a path separator or any other
    /// filename-hostile character.
    #[test]
    fn a_cursor_id_stays_a_safe_bare_filename_component() {
        let id = plan_source_cursor_id(
            "superpowers",
            2,
            Path::new("/tmp/plans/../weird path/superpowers"),
        );
        assert!(
            id.starts_with("plan-superpowers-v2-"),
            "expected the dialect and version segments up front, got `{id}`"
        );
        assert!(
            id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "cursor id `{id}` must stay filename-safe"
        );
    }
}
