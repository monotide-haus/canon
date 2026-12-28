//! `canon runs create`: the bindings and lineage of a dispatch, the `begin` that records it, and its report.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use canon_ingest::PlanSourceConfig;
use canon_learn::guidance::retrieve_guidance;
use canon_learn::{LearnConfig, ParquetStrategyStore};
use canon_model::envelope::{Actor, Envelope, RecordKind};
use canon_model::ids::{ChangeId, RunId, TaskId};
use canon_model::records::{
    ContextSnapshot, PolicySnapshot, Run, RunLineage, RunStatus, SkillSnapshot,
};
use canon_model::{RegimeKey, RoleId};
use canon_store::write_atomic;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::error::DispatchError;
use super::{open_run_store, persist_run, DISPATCH_DIR};
use crate::cli_error::CliErrorExt as _;
use crate::context::{render_json, resolve_repo_root, resolve_surface, ContextOptions};
use crate::context_pack::{
    create_dispatch_pack, load_manifest_spec, ContextPackSpec, PromptBundleSelection,
};

/// What [`begin`] produced: the minted run id, the side-channel path the
/// manifest was written to, and the guidance snapshot recorded into it.
#[derive(Debug, Clone)]
pub struct Begun {
    pub run_id: RunId,
    pub manifest_path: PathBuf,
    pub run: Run,
}

/// Resolve `<repo>`'s configured learn root and open the `strategies`
/// parquet tier (same resolution `canon retrieve` uses — never a second
/// convention).
fn open_strategy_store(repo: &Path) -> ParquetStrategyStore {
    let canon_yaml = repo.join("canon.yaml");
    let learn_config = std::fs::read_to_string(&canon_yaml)
        .ok()
        .and_then(|text| LearnConfig::from_manifest(&text).ok())
        .unwrap_or_default();
    ParquetStrategyStore::open(repo.join(learn_config.root).join("strategies"))
}

/// The two OPTIONAL edges a dispatch may declare (s40
/// (`plan-vs-actual-diff`), task 1.1) — a named struct rather than two
/// adjacent `Option` positionals on [`begin`], so a caller cannot
/// transpose them and so [`DispatchBinding::default`] IS the pre-s40
/// "neither flag given" case by construction.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DispatchBinding {
    /// The plan task this run serves (`Run.task_id`). VALIDATED against
    /// the configured plan corpus before anything is written — see
    /// [`validate_task_binding`].
    pub task_id: Option<TaskId>,
    /// The dispatching actor's session (`--session`), recorded as `actor.session_id` on the run's envelope.
    pub session_id: Option<canon_model::SessionId>,
    /// The run that dispatched this one (`Run.parent_run_id`).
    ///
    /// Deliberately NOT existence-checked. A parent may legitimately be
    /// dispatched by a process that has not yet flushed its own
    /// manifest, so verifying the parent here would make dispatch ORDER
    /// load-bearing — turning a benign race into a hard failure and
    /// forbidding the ordinary case of a child announcing its lineage
    /// first. The `RunId` grammar (a ULID) is the only check: a
    /// malformed value fails at clap parse time ([`parse_run_id`]), and
    /// a `parent_run_id` naming a run that never materializes simply
    /// contributes no observed edge to `canon runs diff`, which
    /// reports and never gates.
    pub parent_run_id: Option<RunId>,
}

/// Optional, caller-declared run metadata. Provider and model are copied
/// verbatim; the actor's id is never used to infer a provider.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DispatchMetadata {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub skill_id: Option<String>,
    pub skill_digest: Option<String>,
    /// Repository-relative explicit ContextPack input manifest.
    pub context_manifest: Option<PathBuf>,
    /// Registered prompt bundle selected as `name@version`.
    pub prompt_bundle: Option<PromptBundleSelection>,
}

/// A `canon runs` value that no parser accepts.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum DispatchArgError {
    /// `--prompt-bundle` without an `@`.
    #[error("prompt bundle must be NAME@VERSION")]
    PromptBundleShape,
    /// `--prompt-bundle` with an empty name or version, or a second `@`.
    #[error("prompt bundle must be NAME@VERSION with non-empty name and version")]
    PromptBundleParts,
    /// `--status` other than `succeeded` or `failed`.
    #[error("`{0}` is not a terminal run status — expected one of: succeeded, failed")]
    UnknownRunStatus(String),
}

/// Parse the CLI's `name@version` prompt bundle selector.
pub fn parse_prompt_bundle(value: &str) -> Result<PromptBundleSelection, DispatchArgError> {
    let (name, version) = value
        .split_once('@')
        .ok_or(DispatchArgError::PromptBundleShape)?;
    if name.is_empty() || version.is_empty() || version.contains('@') {
        return Err(DispatchArgError::PromptBundleParts);
    }
    Ok(PromptBundleSelection {
        name: name.to_string(),
        version: version.to_string(),
    })
}

/// Capture the canonical capability surface AND its immutable ContextPack.
/// This runs before a `RunId` is minted or any run manifest/tier is written,
/// so a missing or unsafe declared input cannot leave a partial run.
fn capture_lineage(
    repo: &Path,
    metadata: &DispatchMetadata,
    guidance: &[canon_model::records::StrategyRef],
    work_ref: Option<String>,
    task_ref: Option<String>,
) -> Result<RunLineage, DispatchError> {
    let surface = resolve_surface(repo, ContextOptions::default());
    let context_bytes = render_json(&surface).into_bytes();
    let context_digest = sha256_digest(&context_bytes);
    let mut spec = match &metadata.context_manifest {
        Some(manifest) => load_manifest_spec(repo, manifest)?,
        None => ContextPackSpec::for_dispatch(
            metadata.provider.clone(),
            metadata.model.clone(),
            metadata.skill_digest.clone(),
            context_digest.clone(),
            surface.capability_version,
            guidance.to_vec(),
        ),
    };
    // Runtime declarations are authoritative for this dispatch. Explicit
    // manifests retain all selected inputs, while these fields identify the
    // actual provider/model/skill and run edges.
    spec.provider = metadata.provider.clone().or(spec.provider);
    spec.model = metadata.model.clone().or(spec.model);
    spec.skill_bundle_digest = metadata.skill_digest.clone().or(spec.skill_bundle_digest);
    spec.prompt_bundle = metadata.prompt_bundle.clone().or(spec.prompt_bundle);
    spec.work_ref = work_ref;
    spec.task_ref = task_ref;
    spec.injected_guidance = guidance.to_vec();
    let (pack, _) = create_dispatch_pack(repo, &spec, &context_bytes, surface.capability_version)?;
    let policy_digest = pack.policy.as_ref().map_or_else(
        || "sha256:absent".to_string(),
        |file| file.content.digest.clone(),
    );
    Ok(RunLineage {
        provider: metadata.provider.clone().or(pack.provider.clone()),
        model: metadata.model.clone().or(pack.model.clone()),
        skill: metadata.skill_id.as_ref().map(|id| SkillSnapshot {
            id: id.clone(),
            digest: metadata.skill_digest.clone(),
        }),
        context: Some(ContextSnapshot {
            digest: context_digest,
            capability_version: surface.capability_version,
            pack_id: Some(pack.id),
        }),
        policy: Some(PolicySnapshot {
            digest: policy_digest,
        }),
    })
}

fn sha256_digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

/// Resolve `task_id` against the repo's configured plan corpus (s40
/// task 1.2), through the SAME `canon.yaml` `plans:` sources and the
/// SAME `canon_ingest::plan_registry` dialect lookup `canon tasks done`
/// resolves a flip through (`crate::gate::run_task`). Never a second
/// source-resolution convention: both reach the operator's configured
/// corpus through the one registry, so neither can consult a plan tree
/// the other cannot see.
///
/// Two deliberate departures from `canon tasks done`, both because
/// this is a READ:
///
/// 1. **The PARSED task set, never the write-back.** Membership is
///    `task_id ∈ PlanParseOutcome::tasks` — the very `Task` candidates
///    `canon ingest-plans` would persist for this source, so a
///    bindable id is by construction an id the corpus actually
///    carries. The write-back trait cannot answer this question:
///    [`canon_ingest::PlanWriteBack::locate_task`] is FILE existence
///    only (its own doc), and `flip_task` — the one row-level probe
///    the trait exposes — returns
///    [`canon_ingest::WriteBackError::Unsupported`] for EVERY id in
///    the shipped superpowers dialect, which would accept
///    `<real-change>#999` and persist exactly the dangling
///    `Run.task_id` this validation exists to prevent.
/// 2. **Every source is considered — under the IMPORTER's admission,
///    not "somebody parsed it".** A change id may legitimately appear
///    in more than one configured source (the plan-import driver's own
///    `duplicate_change_id` diagnostic exists because that happens),
///    so rejection happens only after the whole list is exhausted —
///    never on the first source that merely owns the change document.
///    But mere membership in SOME source's parsed set is the wrong
///    predicate: design D8 gives the FIRST configured occurrence of a
///    `change_id` ownership for the pass and drops every `Task` under a
///    later duplicate, so a row only a later duplicate carries is a row
///    `canon ingest-plans` never persists. s41 (`review-hardening`):
///    that laxer rule accepted `shared-change#2.1` out of a second
///    source and wrote it into the dispatched `Run`, recreating exactly
///    the dangling binding this validation exists to prevent. The rule
///    now comes from ONE place —
///    [`crate::plans::admit_source_candidates`], the same call the
///    importer's own scan loop makes, threading one pass-wide
///    `seen_change_ids` across the sources in config order — so a
///    `--task` is bindable IFF an import pass would persist it, and the
///    two cannot silently drift again.
///
///    `canon tasks done` deliberately keeps its own, laxer rule here and
///    flips the row in whichever source's document carries it: a flip
///    edits a plan DOCUMENT, which exists on disk regardless of which
///    source won the ownership contest, while a binding asserts a
///    `Task` RECORD — and only the winner's records are ever written.
///
/// The bar is therefore the IMPORTER's, not the flipper's: a
/// construct the dialect adapter rejects wholesale (a change dir with
/// no `brief.md`, a markdown file the superpowers dialect
/// reads as a docs README) yields no `Task` candidate, so no id under
/// it is bindable — which is the right answer, because no `Task`
/// record for that id exists in the ledger or ever will, and a
/// `Run.task_id` pointing at one is the dangling binding s40 exists to
/// refuse.
///
/// One deliberate asymmetry inside that shared rule: the importer's
/// watermark cursor may skip an UNCHANGED source before it claims its
/// `change_id`s, so an incremental pass can persist a row a full pass
/// disowns. This read holds no cursor state and therefore always
/// decides as a FULL re-import would — the conservative direction,
/// since a full pass is the durable authority on D8 ownership and the
/// cost of the disagreement is a loud, fixable exit `2` rather than a
/// silently dangling `Run.task_id`.
///
/// Read-only by construction: `PlanAdapter::parse` is the same pure
/// scan+parse `canon ingest-plans` runs before its persist step, and
/// nothing here touches a tier or rewrites a plan document.
///
/// s42 (`close-the-open-loops`) made it `pub(crate)` so `canon
/// evidence add --task` refuses an unknown task through THIS one
/// admission decision (s42 task 4.1's "the same plan-corpus admission
/// `canon runs create --task` uses") rather than a second copy
/// that could drift from the D8 ownership rule above. Body and
/// signature are untouched by that change.
pub(crate) fn validate_task_binding(repo: &Path, task_id: &TaskId) -> Result<(), DispatchError> {
    let named = || task_id.as_str().to_string();
    let sources = crate::plans::load_plan_sources_from_config(&repo.join("canon.yaml"), repo)
        .map_err(|e| match e.cli_error() {
            Some(error) => DispatchError::PlanConfig {
                task_id: named(),
                error,
            },
            None => DispatchError::PlanCorpus {
                task_id: named(),
                detail: e.to_string(),
            },
        })?;
    if sources.is_empty() {
        return Err(DispatchError::NoPlanSources { task_id: named() });
    }

    let mut consulted: Vec<String> = Vec::new();
    // The pass-wide D8 accumulator, threaded across sources in config
    // order exactly as `crate::plans::run` threads its own: order IS
    // the ownership rule, so this may never be reset per source.
    let mut seen_change_ids: BTreeSet<ChangeId> = BTreeSet::new();
    for src in &sources {
        consulted.push(format!("{} @ {}", src.dialect(), src.root().display()));
        // `load_plan_sources_from_config` rejects an unregistered
        // dialect before returning, so this lookup cannot miss — the
        // same reasoning (and the same `expect`) `crate::plans`' own
        // scan loop already states.
        let entry = src
            .entry()
            .expect("dialect validated by load_plan_sources_from_config");
        // An unresolvable source (only possible for an unconfigured
        // root, which `load_plan_sources_from_config` cannot produce)
        // contributes no candidates AND claims no `change_id`, exactly
        // as it contributes nothing to an import pass — the same
        // `resolve_source(...).map(parse).unwrap_or_default()` shape
        // `crate::plans::run` uses, so the two agree even here. A
        // malformed construct INSIDE a resolvable source is
        // skipped-and-named by the adapter itself
        // (`PlanParseOutcome::malformed`), never a panic and never a
        // corpus-level failure — so an unreadable neighbouring
        // document cannot make a perfectly good task id unbindable.
        let Some(root) = src.read_root(repo) else {
            continue;
        };
        let handle = entry.adapter.resolve_source(&PlanSourceConfig {
            root: Some(root.path().to_path_buf()),
        });
        let parsed = handle.map_or_default(|h| entry.adapter.parse(&h));
        let admitted = crate::plans::admit_source_candidates(
            &mut seen_change_ids,
            parsed.changes,
            parsed.tasks,
        );
        if admitted.tasks.iter().any(|task| task.task_id == *task_id) {
            return Ok(());
        }
    }
    Err(DispatchError::TaskNotFound {
        task_id: named(),
        consulted: consulted.join("; "),
    })
}

/// Mint a `Run` (status `Running`), retrieve the role+regime guidance,
/// record it into the run's `injected_guidance`, persist the manifest
/// to `<repo>/.canon/dispatch/<run_id>.json`, and persist the same
/// `Run` into `.canon/progress.db` ([`persist_run`], s42 task 1.1).
/// Returns the [`Begun`] record (run id + path + the in-memory `Run`).
///
/// The MANIFEST is written first, then the run record: the manifest is
/// the artifact a replay and [`end`](super::end::end) both need, so it exists before the
/// store write is attempted. A store that takes no record is an
/// error ([`DispatchError::Store`]), and the manifest stays.
///
/// `binding` carries s40's two optional edges. `binding.task_id` is
/// validated before guidance retrieval, mint, and write, so a rejected
/// id leaves nothing on disk. Unset task/parent keys remain absent.
/// Declared skill metadata is also admitted before mint/write. Every
/// dispatch captures context/policy lineage, even without metadata flags.
pub fn begin(
    repo: &Path,
    role: &RoleId,
    regime_key: &RegimeKey,
    agent_id: &str,
    binding: &DispatchBinding,
    metadata: &DispatchMetadata,
) -> Result<Begun, DispatchError> {
    if regime_key.role() != role.as_str() {
        return Err(DispatchError::RoleRegimeMismatch {
            role: role.as_str().to_string(),
            regime_key: regime_key.as_str().to_string(),
            regime_role: regime_key.role().to_string(),
        });
    }
    if metadata.skill_digest.is_some() && metadata.skill_id.is_none() {
        return Err(DispatchError::SkillDigestWithoutId);
    }
    let repo = resolve_repo_root(repo);
    if let Some(task_id) = &binding.task_id {
        validate_task_binding(&repo, task_id)?;
    }
    // The manifest directory must take the run before the context pack or the manifest is written.
    let dispatch_dir = repo.join(DISPATCH_DIR);
    crate::write_mode::check_writable(&dispatch_dir).map_err(|cause| {
        DispatchError::Unavailable(crate::write_mode::unwritable(&dispatch_dir, &cause))
    })?;
    let run_store = open_run_store(&repo)?;
    let store = open_strategy_store(&repo);
    let guidance = retrieve_guidance(&store, role, regime_key, None);
    // Capture guidance inside the immutable pack before minting the run. A
    // failed pack capture therefore leaves no dispatch manifest or tier row.
    let lineage = capture_lineage(
        &repo,
        metadata,
        &guidance,
        Some(regime_key.as_str().to_string()),
        binding
            .task_id
            .as_ref()
            .map(|task| task.as_str().to_string()),
    )?;
    let run_id = RunId::new();
    let now = Utc::now();
    let mut actor = Actor::new(agent_id.to_string(), role.clone());
    if let Some(session) = &binding.session_id {
        actor = actor.with_session(session.clone());
    }
    let run = Run::new(
        Envelope::current(RecordKind::Run, now, actor)
            .with_authority(crate::authority::for_policy(&repo)),
        run_id,
        None,
        binding.task_id.clone(),
        RunStatus::Running,
        now,
        None,
    )
    .with_injected_guidance(guidance)
    .with_lineage(lineage);
    // The builder, not a field poke — `Run::with_parent_run_id`'s own
    // doc is that the edge is recorded exactly once, at the moment it
    // becomes known; a root dispatch must leave the field untouched so
    // its key stays absent from the manifest.
    let run = match binding.parent_run_id {
        Some(parent) => run.with_parent_run_id(parent),
        None => run,
    };
    let mut run = run;
    if run.envelope.schema == RecordKind::Run.schema_version() {
        let mut val =
            serde_json::to_value(&run).map_err(|e| DispatchError::Serialize(e.to_string()))?;
        canon_store::seal_record(RecordKind::Run, &mut val)
            .map_err(|e| DispatchError::Serialize(e.detail))?;
        run.envelope.digest = val
            .get("digest")
            .and_then(|v| v.as_str())
            .map(ToString::to_string);
    }
    let manifest_path = repo.join(DISPATCH_DIR).join(format!("{run_id}.json"));
    let json =
        serde_json::to_string_pretty(&run).map_err(|e| DispatchError::Serialize(e.to_string()))?;
    // Atomic write (canon-store's shared tempfile+rename primitive): a
    // replay depends on this manifest being complete, so a mid-write
    // kill must never leave a torn `.canon/dispatch/<run_id>.json`.
    write_atomic(&manifest_path, json.as_bytes())?;
    persist_run(&run_store, &run)?;
    Ok(Begun {
        run_id,
        manifest_path,
        run,
    })
}

/// `canon runs create`: the run opened. Binding keys are absent when unset;
/// `lineage` only when the manifest records it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DispatchBeginReport<'a> {
    /// The created item's id: the run id.
    pub id: String,
    pub run_id: String,
    /// The run manifest written.
    pub manifest: String,
    /// The strategies injected into the run (ledger records, their own schema).
    pub injected_guidance: &'a [canon_model::records::StrategyRef],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lineage: Option<&'a RunLineage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_run_id: Option<String>,
    /// Where the run record is kept: `.canon/progress.db`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_store: Option<String>,
}

impl crate::reports::Report for DispatchBeginReport<'_> {
    /// 2.0 (0.51): the store member is `progressStore`.
    const SCHEMA_VERSION: &'static str = "2.0";
}

/// `canon runs create`'s CLI wrapper: `0` on a written manifest, `2`
/// on a usage failure (role/regime mismatch, a task naming no task /
/// plan corpus, a skill digest without an id, a `canon.yaml` whose
/// `storage:` setting cannot be used), `1` on a
/// read/write/serialize failure (the run record included).
pub fn run_begin(
    repo: &Path,
    role: &RoleId,
    regime_key: &RegimeKey,
    agent_id: &str,
    binding: &DispatchBinding,
    metadata: &DispatchMetadata,
    json: bool,
) -> ExitCode {
    match begin(repo, role, regime_key, agent_id, binding, metadata) {
        Ok(begun) => {
            let progress = crate::progress_store::ProgressStore;
            if !json {
                println!(
                    "dispatch {} begun for {} — recorded {} guidance item(s) -> {}",
                    begun.run_id,
                    regime_key.as_str(),
                    begun.run.injected_guidance.len(),
                    begun.manifest_path.display()
                );
                if let Some(task_id) = &begun.run.task_id {
                    println!("  bound to plan task {task_id}");
                }
                if let Some(parent) = begun.run.parent_run_id {
                    println!("  dispatched by run {parent}");
                }
                println!("{}", progress.line());
            }
            let report = DispatchBeginReport {
                id: begun.run_id.to_string(),
                run_id: begun.run_id.to_string(),
                manifest: begun.manifest_path.display().to_string(),
                injected_guidance: &begun.run.injected_guidance,
                lineage: begun.run.lineage.as_ref(),
                task_id: begun.run.task_id.as_ref().map(TaskId::as_str),
                parent_run_id: begun.run.parent_run_id.map(|parent| parent.to_string()),
                progress_store: Some(progress.location()),
            };
            crate::next::finish(
                repo,
                "runs create",
                &crate::next::Scope::Repo,
                false,
                json,
                &report,
            );
            ExitCode::SUCCESS
        }
        Err(err) => ExitCode::from(err.to_cli_error().emit("canon runs create", json)),
    }
}

// ─── s40 (`plan-vs-actual-diff`), task 1: value parsers + the close ───

/// `--task`'s clap `value_parser` (s40 task 1.1), mirroring
/// `crate::retrieve::parse_role`'s established shape: the `TaskId`
/// GRAMMAR check only — `<change_id>#<n>`. Whether such a task EXISTS
/// is [`validate_task_binding`]'s job at dispatch time, against the
/// live plan corpus, because clap has not resolved `--repo` yet.
pub fn parse_task_id(s: &str) -> Result<TaskId, canon_model::ids::JoinKeyError> {
    TaskId::parse(s)
}

/// `--parent-run`'s and `--run`'s clap `value_parser`: the `RunId`
/// grammar (a ULID). For `--parent-run` this is the ONLY check there
/// is — see [`DispatchBinding::parent_run_id`] for why the parent's
/// existence is deliberately not verified.
pub fn parse_run_id(s: &str) -> Result<RunId, canon_model::ids::JoinKeyError> {
    RunId::parse(s)
}

/// s40 (`plan-vs-actual-diff`) tasks 1.1–1.3 plus the run-lifecycle
/// close. Named apart from this module's `tests` so the binding half
/// and the diff half of s40 can be read (and edited) independently.
#[cfg(test)]
pub(crate) mod begin_tests {
    use super::*;
    use serde_json::Value;
    use tempfile::TempDir;

    use crate::context_pack::ContextPackError;
    use crate::dispatch::end::parse_run_status;

    #[test]
    fn the_value_parsers_refuse_in_their_old_words() {
        parse_prompt_bundle("plain").unwrap_err();
        parse_prompt_bundle("a@").unwrap_err();
        parse_run_status("running").unwrap_err();
        parse_task_id("nope").unwrap_err();
        parse_run_id("nope").unwrap_err();
    }

    /// `pub(crate)`, like [`regime`] and [`write_change`]
    /// below, so s42's `tier_tests` composes the SAME dispatch inputs
    /// this module already uses instead of a second, silently
    /// drifting copy of them.
    pub(crate) fn role() -> RoleId {
        RoleId::parse("implementer").expect("a literal role slug")
    }

    pub(crate) fn regime() -> RegimeKey {
        RegimeKey::parse("implementer/canon/dispatch/abc123").expect("a literal regime key")
    }

    /// canon's own changes directory of `repo`, the plan source every
    /// plan reader reads first.
    pub(crate) fn changes_dir(repo: &Path) -> PathBuf {
        repo.join(canon_model::paths::CHANGES_DIR)
    }

    /// One change dir under `root`: a `brief.md` (the admission bar of
    /// canon's own plan source — a change dir without one is not a
    /// change the importer recognizes at all) plus the given
    /// `tasks.md` rows.
    pub(crate) fn write_change(root: &Path, change_id: &str, rows: &str) {
        let change_dir = root.join(change_id);
        std::fs::create_dir_all(&change_dir).expect("creating the change dir");
        std::fs::write(
            change_dir.join("brief.md"),
            format!("# {change_id}\n\n## Why\n\nTo exercise --task resolution.\n"),
        )
        .expect("writing brief.md");
        std::fs::write(change_dir.join("tasks.md"), rows).expect("writing tasks.md");
    }

    /// A repo whose own `.canon/changes` carries one
    /// change with an open row (`1.1`) and an already-done row (`1.2`)
    /// — the smallest tree [`validate_task_binding`] can actually
    /// resolve a task through.
    fn repo_with_plan_corpus() -> TempDir {
        let tmp = tempfile::tempdir().expect("a temp dir");
        std::fs::write(tmp.path().join("canon.yaml"), "project: demo\n")
            .expect("writing canon.yaml");
        write_change(
            &changes_dir(tmp.path()),
            "demo-change",
            "# demo-change — tasks\n\n- [ ] 1.1 Bind a dispatched run to its plan task\n- [x] 1.2 Already flipped\n",
        );
        tmp
    }

    /// A repo configuring ONE `superpowers` plan source holding a
    /// single `writing-plans`-shaped doc with exactly one
    /// `### Task 1:` section — the dialect whose `flip_task` is
    /// `Unsupported`, so it is the one where a write-back-based probe
    /// cannot tell a real row from an invented one.
    fn repo_with_superpowers_corpus() -> TempDir {
        let tmp = tempfile::tempdir().expect("a temp dir");
        std::fs::write(
            tmp.path().join("canon.yaml"),
            "plans:\n  sources:\n    - dialect: superpowers\n      root: plans\n",
        )
        .expect("writing canon.yaml");
        std::fs::create_dir_all(tmp.path().join("plans")).expect("creating the plans dir");
        std::fs::write(
            tmp.path().join("plans").join("sp-plan.md"),
            "# SP Implementation Plan\n\n**Goal:** Prove superpowers row membership.\n\n### Task 1: Adapter\n- [x] wire it up\n",
        )
        .expect("writing the plan doc");
        tmp
    }

    /// A repo whose canon.yaml configures no `plans:` section at all —
    /// the DISTINCT failure `--task` must report separately from an
    /// unknown id.
    pub(crate) fn repo_without_plan_sources() -> TempDir {
        let tmp = tempfile::tempdir().expect("a temp dir");
        std::fs::write(tmp.path().join("canon.yaml"), "project: demo\n")
            .expect("writing canon.yaml");
        tmp
    }

    /// dispatch.manifest.02's byte-identity half. The comparison is
    /// against a `Run` built with a literal `None` task_id and no
    /// `with_parent_run_id` call, carrying only the guidance and lineage
    /// the dispatch captured — so this fails the moment either binding
    /// key starts serializing as `null` instead of vanishing.
    /// Load-bearing beyond cosmetics: canon's write-time idempotence
    /// keys on a content digest over exactly these bytes.
    #[test]
    fn a_dispatch_with_neither_flag_writes_todays_exact_manifest() {
        let tmp = repo_without_plan_sources();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("a dispatch with no binding always succeeds");

        let manifest =
            std::fs::read_to_string(&begun.manifest_path).expect("the manifest was written");
        assert!(
            !manifest.contains("task_id"),
            "a no-flag manifest must carry NO task_id key at all:\n{manifest}"
        );
        assert!(
            !manifest.contains("parent_run_id"),
            "a no-flag manifest must carry NO parent_run_id key at all:\n{manifest}"
        );

        let lineage = begun
            .run
            .lineage
            .clone()
            .expect("a dispatch always records lineage");
        let unbound = Run::new(
            begun.run.envelope.clone(),
            begun.run.run_id,
            None,
            None,
            begun.run.status,
            begun.run.started_at,
            begun.run.ended_at,
        )
        .with_injected_guidance(begun.run.injected_guidance)
        .with_lineage(lineage);
        let expected =
            serde_json::to_string_pretty(&unbound).expect("a Run is always serializable");
        assert_eq!(manifest, expected, "an unbound dispatch must write the run serialized without binding fields, byte for byte");
    }

    #[test]
    fn an_unbound_dispatch_omits_binding_keys_but_records_deterministic_lineage() {
        let tmp = repo_without_plan_sources();
        let surface = resolve_surface(tmp.path(), ContextOptions::default());
        let expected_context_digest = format!(
            "sha256:{:x}",
            Sha256::digest(render_json(&surface).as_bytes())
        );
        let first = begin(
            tmp.path(),
            &role(),
            &regime(),
            "omp-agent",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("an unbound dispatch succeeds");
        let second = begin(
            tmp.path(),
            &role(),
            &regime(),
            "different-agent",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("a repeated dispatch succeeds");

        let first_manifest: Value =
            serde_json::from_slice(&std::fs::read(&first.manifest_path).unwrap()).unwrap();
        let second_manifest: Value =
            serde_json::from_slice(&std::fs::read(&second.manifest_path).unwrap()).unwrap();
        for manifest in [&first_manifest, &second_manifest] {
            assert!(
                manifest.get("task_id").is_none(),
                "unbound dispatch must omit task_id"
            );
            assert!(
                manifest.get("parent_run_id").is_none(),
                "root dispatch must omit parent_run_id"
            );
            assert!(
                manifest["lineage"].get("provider").is_none(),
                "provider must not be inferred from agent_id"
            );
            assert!(manifest["lineage"].get("model").is_none());
            assert!(manifest["lineage"].get("skill").is_none());
            assert_eq!(
                manifest["lineage"]["context"]["digest"],
                expected_context_digest
            );
            assert_eq!(
                manifest["lineage"]["context"]["capability_version"],
                surface.capability_version
            );
            assert_eq!(manifest["lineage"]["policy"]["digest"], "sha256:absent");
        }
        assert_eq!(
            serde_json::to_vec(&first_manifest["lineage"]).unwrap(),
            serde_json::to_vec(&second_manifest["lineage"]).unwrap(),
            "context/policy lineage is byte-stable for the same repo despite new run/actor identities"
        );
    }

    #[test]
    fn declared_provider_model_and_skill_are_copied_verbatim() {
        let tmp = repo_without_plan_sources();
        let metadata = DispatchMetadata {
            provider: Some("provider with spaces".into()),
            model: Some("model/@declared".into()),
            skill_id: Some("skill-id".into()),
            skill_digest: Some("sha256:skill-digest".into()),
            ..DispatchMetadata::default()
        };
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "agent-provider-looking",
            &DispatchBinding::default(),
            &metadata,
        )
        .expect("declared metadata dispatches");
        assert_eq!(
            begun.run.lineage.as_ref().unwrap().provider.as_deref(),
            Some("provider with spaces")
        );
        assert_eq!(
            begun.run.lineage.as_ref().unwrap().model.as_deref(),
            Some("model/@declared")
        );
        assert_eq!(
            begun.run.lineage.as_ref().unwrap().skill,
            Some(SkillSnapshot {
                id: "skill-id".into(),
                digest: Some("sha256:skill-digest".into())
            })
        );
    }

    #[test]
    fn explicit_manifest_and_prompt_bundle_are_recorded_in_dispatch_pack() {
        let tmp = repo_without_plan_sources();
        std::fs::write(tmp.path().join("selected.md"), "selected input\n").unwrap();
        std::fs::write(tmp.path().join("system.md"), "system prompt\n").unwrap();
        let bundle_spec = ContextPackSpec {
            manifest_version: 1,
            prompt_system: Some(PathBuf::from("system.md")),
            ..ContextPackSpec::default()
        };
        crate::context_pack::register_prompt_bundle(tmp.path(), "reviewer", "v1", &bundle_spec)
            .unwrap();
        let manifest = tmp.path().join("inputs.json");
        let explicit_spec = ContextPackSpec {
            manifest_version: 1,
            selected_docs: vec![PathBuf::from("selected.md")],
            ..ContextPackSpec::default()
        };
        std::fs::write(&manifest, serde_json::to_vec(&explicit_spec).unwrap()).unwrap();
        let metadata = DispatchMetadata {
            context_manifest: Some(PathBuf::from("inputs.json")),
            prompt_bundle: Some(PromptBundleSelection {
                name: "reviewer".into(),
                version: "v1".into(),
            }),
            ..DispatchMetadata::default()
        };
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &metadata,
        )
        .unwrap();
        let pack_id = begun
            .run
            .lineage
            .as_ref()
            .unwrap()
            .context
            .as_ref()
            .unwrap()
            .pack_id
            .clone()
            .unwrap();
        let pack = crate::context_pack::show(tmp.path(), &pack_id).unwrap();
        assert_eq!(pack.selected_docs.len(), 1);
        assert_eq!(pack.selected_docs[0].path, "selected.md");
        assert_eq!(pack.prompt_bundle.as_ref().unwrap().name, "reviewer");
        assert_eq!(pack.prompt_bundle.as_ref().unwrap().version, "v1");
    }

    #[test]
    fn tampered_selected_prompt_bundle_is_rejected_before_dispatch_write() {
        let tmp = repo_without_plan_sources();
        std::fs::write(tmp.path().join("system.md"), "system prompt\n").unwrap();
        let bundle_spec = ContextPackSpec {
            manifest_version: 1,
            prompt_system: Some(PathBuf::from("system.md")),
            ..ContextPackSpec::default()
        };
        crate::context_pack::register_prompt_bundle(tmp.path(), "reviewer", "v1", &bundle_spec)
            .unwrap();
        let bundle_path = tmp.path().join(".canon/prompts/reviewer/v1.json");
        let mut bundle: Value =
            serde_json::from_slice(&std::fs::read(&bundle_path).unwrap()).unwrap();
        bundle["digest"] = Value::String("sha256:tampered".into());
        std::fs::write(&bundle_path, serde_json::to_vec(&bundle).unwrap()).unwrap();
        let metadata = DispatchMetadata {
            prompt_bundle: Some(PromptBundleSelection {
                name: "reviewer".into(),
                version: "v1".into(),
            }),
            ..DispatchMetadata::default()
        };
        let error = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &metadata,
        )
        .unwrap_err();
        assert!(matches!(
            error,
            DispatchError::ContextPack(ContextPackError::PromptBundle { .. })
        ));
        assert!(!tmp.path().join(DISPATCH_DIR).exists());
    }

    #[test]
    fn skill_digest_without_skill_id_is_rejected_before_writing() {
        let tmp = repo_without_plan_sources();
        let metadata = DispatchMetadata {
            skill_digest: Some("sha256:orphan".into()),
            ..DispatchMetadata::default()
        };
        let error = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &metadata,
        )
        .expect_err("a digest without an id is invalid usage");
        assert!(matches!(error, DispatchError::SkillDigestWithoutId));
        assert!(error.is_usage());
        assert!(
            !tmp.path().join(DISPATCH_DIR).exists(),
            "usage refusal must not mint or write"
        );
    }

    #[test]
    fn policy_digest_distinguishes_absence_from_raw_present_bytes() {
        let tmp = repo_without_plan_sources();
        let absent = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("dispatch without policy succeeds");
        let absent_digest = absent
            .run
            .lineage
            .as_ref()
            .unwrap()
            .policy
            .as_ref()
            .unwrap()
            .digest
            .clone();
        std::fs::create_dir_all(tmp.path().join(".canon")).unwrap();
        let raw_policy = b"trust_required:\n  p1: human\n";
        std::fs::write(tmp.path().join(".canon/policy.yaml"), raw_policy).unwrap();
        let present = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("dispatch with policy succeeds");
        let present_digest = present
            .run
            .lineage
            .as_ref()
            .unwrap()
            .policy
            .as_ref()
            .unwrap()
            .digest
            .clone();
        assert_eq!(present_digest, sha256_digest(raw_policy));
        assert_ne!(absent_digest, present_digest);
        assert!(absent_digest.starts_with("sha256:"));
    }

    /// Task 1.3's round-trip half. The parent is a freshly minted
    /// `RunId` with no manifest of its own — deliberately, since
    /// `--parent-run` is documented NOT to verify the parent exists
    /// (a parent may not have flushed yet).
    #[test]
    fn a_dispatch_with_both_flags_round_trips_both_fields() {
        let tmp = repo_with_plan_corpus();
        let task_id = TaskId::parse("demo-change#1.1").expect("a literal task id");
        let parent = RunId::new();

        let binding = DispatchBinding {
            task_id: Some(task_id.clone()),
            parent_run_id: Some(parent),
            ..Default::default()
        };
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect("a task that exists in the corpus dispatches");

        let manifest =
            std::fs::read_to_string(&begun.manifest_path).expect("the manifest was written");
        let round_tripped: Run =
            serde_json::from_str(&manifest).expect("the manifest deserializes as a Run");
        assert_eq!(round_tripped.task_id, Some(task_id));
        assert_eq!(round_tripped.parent_run_id, Some(parent));
    }

    /// Membership asks whether the row EXISTS, never whether it is
    /// still open: a run may legitimately be dispatched against an
    /// already-flipped task (a follow-up, a re-run). The parsed `Task`
    /// set carries both states, so a `[x]` row is as bindable as a
    /// `[ ]` one.
    #[test]
    fn an_already_flipped_row_is_still_a_bindable_task() {
        let tmp = repo_with_plan_corpus();
        let task_id = TaskId::parse("demo-change#1.2").expect("a literal task id");
        let binding = DispatchBinding {
            task_id: Some(task_id.clone()),
            parent_run_id: None,
            ..Default::default()
        };
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect("an already-done task is still a real task");
        assert_eq!(begun.run.task_id, Some(task_id));
    }

    /// Resolution must not write: it is a pure `PlanAdapter::parse`,
    /// the same scan `canon ingest-plans` performs before its persist
    /// step, and nothing here touches a plan document.
    #[test]
    fn validating_a_task_never_mutates_the_plan_document() {
        let tmp = repo_with_plan_corpus();
        let tasks_md = changes_dir(tmp.path()).join("demo-change").join("tasks.md");
        let before = std::fs::read_to_string(&tasks_md).expect("the fixture tasks.md");

        let binding = DispatchBinding {
            task_id: Some(TaskId::parse("demo-change#1.1").expect("a literal task id")),
            parent_run_id: None,
            ..Default::default()
        };
        begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect("the dispatch succeeds");

        assert_eq!(
            std::fs::read_to_string(&tasks_md).expect("tasks.md still readable"),
            before,
            "resolving a task must leave the document byte-identical"
        );
    }

    /// Task 1.2: loud, naming the id, and — the point of validating
    /// BEFORE the mint — nothing at all on disk.
    #[test]
    fn an_unknown_row_fails_loud_naming_the_id_and_persists_no_manifest() {
        let tmp = repo_with_plan_corpus();
        let binding = DispatchBinding {
            task_id: Some(TaskId::parse("demo-change#9.9").expect("a literal task id")),
            parent_run_id: None,
            ..Default::default()
        };
        let err = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect_err("a row that is not in the document must be rejected");

        assert!(
            matches!(err, DispatchError::TaskNotFound { .. }),
            "expected TaskNotFound, got {err:?}"
        );
        assert!(
            err.to_string().contains("demo-change#9.9"),
            "the message must name the rejected id: {err}"
        );
        assert!(
            err.is_usage(),
            "an unknown --task is a fixable invocation, exit 2"
        );
        assert!(
            !tmp.path().join(DISPATCH_DIR).exists(),
            "a rejected binding must leave no dispatch record behind"
        );
    }

    /// The loop-exhaustion path: no configured source locates the
    /// CHANGE at all, so the message names every source consulted.
    #[test]
    fn a_change_no_source_carries_fails_loud_naming_the_sources_consulted() {
        let tmp = repo_with_plan_corpus();
        let binding = DispatchBinding {
            task_id: Some(TaskId::parse("no-such-change#1.1").expect("a literal task id")),
            parent_run_id: None,
            ..Default::default()
        };
        let err = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect_err("an unknown change must be rejected");

        assert!(
            matches!(err, DispatchError::TaskNotFound { .. }),
            "expected TaskNotFound, got {err:?}"
        );
        let message = err.to_string();
        assert!(
            message.contains("no-such-change#1.1"),
            "the message must name the rejected id: {message}"
        );
    }

    /// Task 1.2's second half: "there is nowhere for any id to be
    /// right" must read differently from "your id is wrong".
    #[test]
    fn a_repo_with_no_plan_sources_reports_distinctly_from_an_unknown_task() {
        let tmp = repo_without_plan_sources();
        let binding = DispatchBinding {
            task_id: Some(TaskId::parse("demo-change#1.1").expect("a literal task id")),
            parent_run_id: None,
            ..Default::default()
        };
        let err = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect_err("--task against no corpus must be rejected");

        assert!(
            matches!(err, DispatchError::NoPlanSources { .. }),
            "expected NoPlanSources, got {err:?}"
        );
        assert!(err.is_usage());
        assert!(
            !tmp.path().join(DISPATCH_DIR).exists(),
            "a rejected binding must leave no dispatch record behind"
        );
    }

    /// BLOCKER regression (`ReviewDispatch`): the superpowers dialect's
    /// `flip_task` returns `WriteBackError::Unsupported` for EVERY id,
    /// so a write-back-based probe accepted `<real-change>#<anything>`
    /// the moment `locate_task` found the change's document — and
    /// persisted exactly the dangling `Run.task_id` this validation
    /// exists to prevent. Membership now comes from the parsed task
    /// set, which knows `sp-plan` has a `Task 1` and no `Task 9`.
    #[test]
    fn a_nonexistent_superpowers_row_is_rejected_even_though_its_change_doc_exists() {
        let tmp = repo_with_superpowers_corpus();
        let binding = DispatchBinding {
            task_id: Some(TaskId::parse("sp-plan#9").expect("a literal task id")),
            parent_run_id: None,
            ..Default::default()
        };
        let err = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect_err("a section the plan doc does not have is not a bindable task");

        assert!(
            matches!(err, DispatchError::TaskNotFound { .. }),
            "expected TaskNotFound, got {err:?}"
        );
        let message = err.to_string();
        assert!(
            message.contains("sp-plan#9"),
            "the message must name the rejected id: {message}"
        );
        assert!(
            message.contains("superpowers"),
            "the message must name the sources consulted: {message}"
        );
        assert!(
            !tmp.path().join(DISPATCH_DIR).exists(),
            "a rejected binding must leave no dispatch record behind"
        );
    }

    /// The other half of the same blocker: tightening the check must
    /// not cost the dialect its genuinely valid ids. A `### Task 1:`
    /// section IS a `Task` candidate, so `sp-plan#1` binds — in the
    /// dialect that cannot flip at all.
    #[test]
    fn a_real_superpowers_row_is_bindable_in_the_dialect_that_cannot_flip() {
        let tmp = repo_with_superpowers_corpus();
        let task_id = TaskId::parse("sp-plan#1").expect("a literal task id");
        let binding = DispatchBinding {
            task_id: Some(task_id.clone()),
            parent_run_id: None,
            ..Default::default()
        };
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect("a section the plan doc DOES have is bindable");
        assert_eq!(begun.run.task_id, Some(task_id));
    }

    /// canon's own `.canon/changes` and a configured `superpowers`
    /// source that BOTH carry a `shared-change` document, each with a
    /// row the other lacks — the exact shape design D8's
    /// `duplicate_change_id` diagnostic exists for, and the shape s41
    /// (`review-hardening`) caught `--task` admitting wrongly. canon's
    /// own source is read first, so it owns the id.
    fn repo_with_a_duplicated_change_id() -> TempDir {
        let tmp = tempfile::tempdir().expect("a temp dir");
        std::fs::write(
            tmp.path().join("canon.yaml"),
            "plans:\n  sources:\n    - dialect: superpowers\n      root: second\n",
        )
        .expect("writing canon.yaml");
        write_change(
            &changes_dir(tmp.path()),
            "shared-change",
            "- [ ] 1.1 Only in the first source\n",
        );
        std::fs::create_dir_all(tmp.path().join("second")).expect("creating the second source");
        std::fs::write(
            tmp.path().join("second").join("shared-change.md"),
            "# Shared Implementation Plan\n\n**Goal:** Only in the second source.\n\n### Task 2: Second\n- [ ] only here\n",
        )
        .expect("writing the plan doc");
        tmp
    }

    /// Every `TaskId` the `superpowers` dialect ACTUALLY parses out of
    /// one source root, with no cross-source admission applied — the raw
    /// `PlanAdapter::parse` set, so a test can tell "the row is not
    /// there" apart from "the row is there and D8 disowns it".
    fn parsed_task_ids(root: &Path) -> Vec<TaskId> {
        let entry = canon_ingest::find_plan_adapter("superpowers")
            .expect("the superpowers dialect is registered");
        let handle = entry
            .adapter
            .resolve_source(&PlanSourceConfig {
                root: Some(root.to_path_buf()),
            })
            .expect("a configured root resolves");
        entry
            .adapter
            .parse(&handle)
            .tasks
            .into_iter()
            .map(|task| task.task_id)
            .collect()
    }

    /// BLOCKER regression (`ReReviewDispatch`, s41 `review-hardening`)
    /// — and the INVERSION of what this case asserted in s40, when it
    /// was named for a later source's row STILL BINDING. Searching every
    /// configured source is the right shape for the NOT-FOUND message
    /// and the wrong rule for admission: design D8 gives the FIRST
    /// configured occurrence of `shared-change` ownership of the whole
    /// pass, so a real `canon ingest-plans` persists `shared-change#1.1`
    /// and drops `shared-change#2` along with its disowned `Change`.
    /// Binding the dropped row wrote precisely the dangling
    /// `Run.task_id` this validation exists to refuse — a task edge
    /// pointing at a `Task` record that exists nowhere and never will.
    #[test]
    fn a_row_only_a_later_duplicate_of_the_change_id_carries_is_refused_as_the_importer_skips_it() {
        let tmp = repo_with_a_duplicated_change_id();
        // The row is unambiguously THERE in the second source: what
        // follows is an admission refusal, not a parse miss.
        let refused = TaskId::parse("shared-change#2").expect("a literal task id");
        assert!(
            parsed_task_ids(&tmp.path().join("second")).contains(&refused),
            "the fixture's second source must really carry the row this test expects to be DISOWNED, not missing"
        );

        let binding = DispatchBinding {
            task_id: Some(refused),
            parent_run_id: None,
            ..Default::default()
        };
        let err = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect_err("a row no import pass would persist is not bindable");
        assert!(
            matches!(err, DispatchError::TaskNotFound { .. }),
            "expected TaskNotFound, got {err:?}"
        );
        let message = err.to_string();
        assert!(
            message.contains("shared-change#2"),
            "the message must name the rejected id: {message}"
        );
        assert!(
            err.is_usage(),
            "an unbindable --task is a fixable invocation, exit 2"
        );
        assert!(
            !tmp.path().join(DISPATCH_DIR).exists(),
            "a rejected binding must leave no dispatch record behind"
        );
    }

    /// The other half of that inversion: mirroring the importer must
    /// not cost the FIRST-configured source its rows. `shared-change#1.1`
    /// is exactly what a real pass persists out of this corpus, so it
    /// stays bindable — the predicate is "would `canon ingest-plans`
    /// persist this task", never the blunter "is its change id
    /// duplicated".
    #[test]
    fn the_first_sources_row_still_binds_when_a_later_source_duplicates_its_change_id() {
        let tmp = repo_with_a_duplicated_change_id();
        let task_id = TaskId::parse("shared-change#1.1").expect("a literal task id");
        let binding = DispatchBinding {
            task_id: Some(task_id.clone()),
            parent_run_id: None,
            ..Default::default()
        };
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding,
            &DispatchMetadata::default(),
        )
        .expect("the row an import pass DOES persist is bindable");
        assert_eq!(begun.run.task_id, Some(task_id));
    }

    /// Rejection still happens only once the WHOLE source list has been
    /// considered: a row neither source carries names both, even though
    /// the second source lost its `shared-change` ownership contest and
    /// contributed no candidate at all.
    #[test]
    fn a_row_no_source_carries_names_every_source_consulted_across_a_duplicate() {
        let tmp = repo_with_a_duplicated_change_id();
        let missing = DispatchBinding {
            task_id: Some(TaskId::parse("shared-change#9.9").expect("a literal task id")),
            parent_run_id: None,
            ..Default::default()
        };
        let err = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &missing,
            &DispatchMetadata::default(),
        )
        .expect_err("a row no source carries must be rejected");
        let message = err.to_string();
        for (dialect, root) in [
            ("canon", changes_dir(tmp.path())),
            ("superpowers", tmp.path().join("second")),
        ] {
            let root_path = root.display().to_string();
            assert!(
                message.contains(dialect) && message.contains(&root_path),
                "every source must be named before rejecting; missing `{dialect} @ {root_path}` in: {message}"
            );
        }
    }

    #[test]
    fn the_binding_value_parsers_check_grammar_only() {
        parse_task_id("demo-change#1.1").unwrap();
        assert!(
            parse_task_id("no-such-change#9.9").is_ok(),
            "grammar, not existence — existence is checked at dispatch time"
        );
        parse_task_id("missing-the-separator").unwrap_err();
        parse_run_id("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap();
        parse_run_id("not-a-ulid").unwrap_err();
    }
}
