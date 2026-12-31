//! `canon scenarios create --id <area>.<surface>.<nn> --title <label> [--feature
//! <path>]` + `canon features create --id <area>.<surface> --title <label>` (s16
//! `s16-plugin-extensibility`, P5 `corpus-authoring-scaffold` —
//! INDEPENDENT of s16 P1-P4: a `.feature`-authoring convenience, never
//! a plugin concern, tasks.md task group 5): the two scaffold commands
//! that write S11-conformant `.feature` corpus content directly,
//! matching the leading provenance/tag/header shape `canon_fmt::gherkin::scan`
//! now accepts (while retaining trailing-form compatibility) — never a new
//! `RecordKind`, and NO ledger record of any kind (spec.md's own
//! requirement text: "writes NO ledger record of any kind; its only
//! output is the `.feature` file").
//!
//! # Byte shape
//! ```text
//! Feature: <label>
//!   # canon: {"schema":1,"at":"...","actor":{"agent_id":"..."}}
//!
//!   # canon: {"schema":1,"at":"...","actor":{"agent_id":"..."}}
//!   [@subject:<id>]
//!   [@lane:<value>]
//!   [@case:<value>]
//!   [@proof:<package|stack|live>]
//!   [@flow:<change>.<F-id>]
//!   @<area>.<surface>.<nn>
//!   Scenario: <label>
//!     Given a step
//! ```
//! Scenario provenance leads its tag/header block. The scanner accepts
//! this leading form and the existing first-non-blank-line-after-header
//! form, while Feature provenance stays directly after `Feature:`.
//! A blank line separates the `Feature:` block from the first
//! `Scenario:` block, and every subsequent scenario block from its
//! predecessor.
//! [`run_scenario_new`] produces this via [`append_scenario_block`]'s
//! trim-and-rejoin — the SAME helper whether the file is brand new
//! (created by [`run_feature_new`], or minted fresh by
//! [`run_scenario_new`] itself) or already carries scenarios.
//!
//! # Deterministic provenance, never a bare `Utc::now()`
//! [`run_scenario_new`]/[`run_feature_new`] take `at: DateTime<Utc>` as an
//! EXPLICIT parameter — `main.rs`'s dispatch match arms are the ONE
//! place `Utc::now()` is ever called for these commands, truncated to
//! whole seconds there, so a file this module writes in ONE invocation
//! never straddles two different timestamps even when it stamps two
//! provenance comments at once. The actor is supplied by the caller,
//! with the CLI defaulting to `CANON_ACTOR` then `canon-scaffold`.
//!
//! # Writes NO ledger record
//! Neither function touches `canon-store`/`GitTier` at all — the ONLY
//! side effect either has is the one `.feature` file write (module doc
//! above).

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use canon_model::family::FamilyKind;
use canon_model::family::feature::FeatureProvenance;
use canon_model::{Actor, ChangeId, ProjectId, ProofLevel, ScenarioId, SubjectId};
use chrono::{DateTime, Utc};

use schemars::JsonSchema;
use serde::Serialize;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::inventory::{SpecRoot, SyncCtx};
use crate::reports::Report;

/// `<area>.<surface>` — `canon features create`'s own tag shape. No
/// [`ScenarioId`]-like newtype exists for this bare 2-segment grammar
/// (`canon_model::ids`'s own module doc: eight join-spine keys, no
/// bare-surface ninth), so this mirrors `ScenarioId`'s own per-segment
/// grammar (`[a-z0-9-]+`, `canon_model::ids::is_scenario_id`'s
/// `ok_segment`) exactly, rather than inventing a looser one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaSurface {
    pub area: String,
    pub surface: String,
}

fn is_segment(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A `canon features create` / `canon scenarios create` operand that no parser accepts.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScaffoldArgError {
    /// `<area>.<surface>` without exactly one `.`.
    #[error(
        "invalid <area>.<surface> `{0}`: expected exactly one `.` separator (grammar `[a-z0-9-]+\\.[a-z0-9-]+`, matching `ScenarioId`'s own first two segments)"
    )]
    AreaSurfaceSeparator(String),
    /// `<area>.<surface>` with a segment outside `[a-z0-9-]+`.
    #[error(
        "invalid <area>.<surface> `{0}`: both segments must match `[a-z0-9-]+` (matching `ScenarioId`'s own first two segments)"
    )]
    AreaSurfaceSegment(String),
    /// `<lane>` that is not a kebab-case slug.
    #[error("invalid lane `{0}`: expected a kebab-case slug (`[a-z0-9]+(-[a-z0-9]+)*`)")]
    Lane(String),
}

impl AreaSurface {
    pub fn parse(s: &str) -> Result<Self, ScaffoldArgError> {
        let parts: Vec<&str> = s.split('.').collect();
        let [area, surface] = parts.as_slice() else {
            return Err(ScaffoldArgError::AreaSurfaceSeparator(s.to_string()));
        };
        if !is_segment(area) || !is_segment(surface) {
            return Err(ScaffoldArgError::AreaSurfaceSegment(s.to_string()));
        }
        Ok(Self {
            area: (*area).to_string(),
            surface: (*surface).to_string(),
        })
    }
}

/// `<tag>`'s `clap` value parser (`canon scenarios create`) — reuses
/// [`ScenarioId::parse`] verbatim, never a second `<area>.<surface>.<nn>`
/// grammar, save for stripping AT MOST one leading `@` first (s26 D3):
/// `@story.x.01` and `story.x.01` are equivalent INPUT spellings for this
/// one `clap` boundary (the `@`-prefixed form is what scenario bodies
/// themselves use, e.g. `Scenario: @story.x.01`) — [`ScenarioId::parse`]
/// itself is called with the (possibly-stripped) rest verbatim, so its
/// grammar and every other call site (gate evidence matching, inventory
/// sync, query scope filters) stays untouched and `@`-free.
pub fn parse_scenario_tag(s: &str) -> Result<ScenarioId, canon_model::ids::JoinKeyError> {
    ScenarioId::parse(s.strip_prefix('@').unwrap_or(s))
}

/// `<surface>`'s `clap` value parser (`canon features create`).
pub fn parse_area_surface(s: &str) -> Result<AreaSurface, ScaffoldArgError> {
    AreaSurface::parse(s)
}

/// `<lane>`'s `clap` value parser (`canon scenarios create`) — the same
/// kebab-slug grammar used by model `domain` values.
pub fn parse_lane_slug(s: &str) -> Result<String, ScaffoldArgError> {
    let valid = !s.is_empty()
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !s.contains("--");
    if valid {
        Ok(s.to_string())
    } else {
        Err(ScaffoldArgError::Lane(s.to_string()))
    }
}

/// The 2-space-indented `# canon: {...}` comment line every
/// `Feature:`/`Scenario:` header in this module's output carries,
/// built fresh per call so a caller stamping two headers in one write
/// can still reuse the SAME `at`/actor for both.
fn provenance_line(at: DateTime<Utc>, actor: &Actor) -> String {
    let prov = FeatureProvenance::new(1, at, actor.clone());
    format!("  {}", prov.render_comment_line())
}

/// Every `@<area>.<surface>.<nn>`-shaped tag anywhere under `root`'s
/// `kind=feature/` corpus (`gherkin::scan`'s own `scenario_ids` — every
/// tag found, whether or not it paired with a following `Scenario:`
/// header, unlike `crate::inventory::scan_feature_corpus`'s paired-only
/// `scenarios`) — used ONLY for duplicate-tag existence checking here
/// (never a second, title/digest-resolving copy of that scan, which
/// duplicate detection doesn't need).
fn corpus_tags(root: &Path) -> BTreeSet<String> {
    let mut tags = BTreeSet::new();
    for path in canon_fmt::util::feature_files(root) {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        tags.extend(canon_fmt::gherkin::scan(&text).scenario_ids);
    }
    tags
}

/// The optional classification tags a scaffolded scenario carries, in
/// the order they are written above its id tag.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScenarioAxes<'a> {
    pub subject: Option<&'a str>,
    pub lane: Option<&'a str>,
    pub case: Option<&'a str>,
    /// `package`, `stack` or `live` (0.56), written as `@proof:<value>`.
    pub proof: Option<&'a str>,
    /// `<change>.<F-id>` of the brief flow step this scenario covers
    /// (0.19 D4), written as `@flow:<value>`.
    pub flow: Option<&'a str>,
}

/// Append one scenario block. Provenance leads the block, followed by
/// the optional subject/lane/case/proof/flow tags in that order, then the id tag
/// and header.
fn append_scenario_block(
    existing: &str,
    tag: &str,
    title: &str,
    prov_line: &str,
    axes: ScenarioAxes<'_>,
) -> String {
    let mut block = String::new();
    block.push_str(prov_line);
    block.push('\n');
    for (axis, value) in [
        ("subject", axes.subject),
        ("lane", axes.lane),
        ("case", axes.case),
        ("proof", axes.proof),
        ("flow", axes.flow),
    ] {
        if let Some(value) = value {
            block.push_str(&format!("  @{axis}:{value}\n"));
        }
    }
    block.push_str(&format!(
        "  @{tag}\n  Scenario: {title}\n    Given a step\n"
    ));
    let trimmed = existing.trim_end_matches('\n');
    let mut out = String::with_capacity(trimmed.len() + block.len() + 2);
    out.push_str(trimmed);
    out.push_str("\n\n");
    out.push_str(&block);
    out
}
/// Where `<area>.<surface>`'s `.feature` file lives under `root`:
/// `<root>/kind=feature/area=<area>/<surface>.feature` (0.17 D1), the
/// directory [`FamilyKind::Feature`]'s descriptor declares.
pub fn resolve_feature_path(root: &SpecRoot, area: &str, surface: &str) -> PathBuf {
    root.root
        .join(FamilyKind::Feature.layout_descriptor().corpus_dir())
        .join(format!("area={area}"))
        .join(format!("{surface}.feature"))
}

/// Refuse a scaffold write under a root still on the pre-0.17 layout
/// (0.17 D1): writing `kind=feature/` beside `features/kind=feature/`
/// would leave a root no reader accepts. `Err` is the message without
/// the command prefix, naming the root and `canon migrate`.
fn refuse_pre_0_17(repo: &Path, root: &SpecRoot) -> Result<(), String> {
    match crate::inventory::pre_0_17_detail(repo, root) {
        Some(detail) => Err(format!("{detail}; nothing written")),
        None => Ok(()),
    }
}

/// D3: whether `path` (already resolved to an absolute path) falls
/// under `root`'s directory — a canonicalized, path-component-wise
/// prefix check (`Path::starts_with` compares whole components, so a
/// root named `specs` never falsely accepts a sibling `specs2`), never
/// a naive string-prefix compare.
fn path_under_root(path: &Path, root: &Path) -> bool {
    canonicalize_best_effort(path).starts_with(canonicalize_best_effort(root))
}

/// Whether `path` is a `.feature` file of the `kind=feature/` corpus of one of `roots`, links followed, and not in git's own
/// folder.
fn in_feature_corpus(path: &Path, roots: &[SpecRoot]) -> bool {
    let file = canonicalize_best_effort(path);
    let corpus = FamilyKind::Feature.layout_descriptor().corpus_dir();
    file.extension().is_some_and(|end| end == "feature")
        && !file
            .components()
            .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
        && roots
            .iter()
            .any(|root| file.starts_with(canonicalize_best_effort(&root.root.join(&corpus))))
}

/// Canonicalize as much of `path` as already exists on disk, then
/// append whatever tail doesn't (a target `.feature` file, or even its
/// whole `specs/` root, may not exist yet at validation time — plain
/// `fs::canonicalize` would hard-fail on that). Resolving the deepest
/// EXISTING ancestor (symlinks included) keeps the component-wise
/// prefix check in [`path_under_root`] meaningful before any directory
/// is ever created, since both the root and the candidate path walk up
/// to and resolve through the same real ancestor.
fn canonicalize_best_effort(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut tail: Vec<&std::ffi::OsStr> = Vec::new();
    loop {
        if let Ok(canon) = existing.canonicalize() {
            let mut out = canon;
            for component in tail.iter().rev() {
                out.push(component);
            }
            return out;
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name);
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// Pick the ONE configured `specs.roots[]` entry a scaffold write
/// lands under — the single owner of that choice for BOTH
/// [`run_feature_new`] and [`run_scenario_new`]'s tag-derived path, so
/// the two commands can never drift into two different disambiguation
/// rules or two differently-worded refusals. `Err` carries the
/// operator-facing message WITHOUT a leading `canon <cmd>: ` prefix;
/// each caller prints it behind its own prefix exactly as it prints
/// every other refusal it owns.
///
/// Resolution, in order: an explicit `project` selects by id at ANY
/// root count; absent it, a lone configured root is unambiguous and is
/// taken as-is (the single-root repo never has to learn the flag
/// exists); anything else refuses loud, never a guess.
///
/// Selection is by CONFIGURED ID, never by directory, for three
/// reasons that all point the same way: the id is what the operator
/// already wrote in `canon.yaml` and the only handle they have on a
/// root, it is literally what becomes the `project_id` of every record
/// `canon inventory sync` later materializes from this corpus (so
/// naming it here is naming the key), and a directory-shaped bypass
/// would resolve to a synthetic root carrying
/// `crate::inventory::default_root_id()` instead of the configured id
/// — silently mis-keying the very corpus the write is joining. That
/// directory bypass is `canon inventory sync --spec-root`'s
/// deliberately DIFFERENT job (an ad hoc root OUTSIDE config, whose id
/// is immaterial to a read-and-validate pass), never this one's.
fn resolve_spec_root<'a>(
    command: &str,
    roots: &'a [SpecRoot],
    project: Option<&ProjectId>,
) -> Result<&'a SpecRoot, String> {
    // Every refusal below names the full configured set: the operator
    // who got the id wrong, or didn't know one was needed, learns the
    // exact accepted values from the refusal itself.
    let configured = || {
        roots
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    match (project, roots) {
        (Some(id), _) => roots.iter().find(|r| &r.id == id).ok_or_else(|| {
            format!(
                "`--project {}` names no configured `specs.roots[]` entry (configured ids: {})",
                id.as_str(),
                configured()
            )
        }),
        (None, [one]) => Ok(one),
        (None, many) => Err(format!(
            "{} configured `specs.roots[]` entries (ids: {}); pass `--project <id>` to select which one `{command}` writes under",
            many.len(),
            configured()
        )),
    }
}

/// The validator of `scenarios create` and `features create` (`crate::validators`): a value canon writes as one line of a
/// file holds no line break.
pub(crate) fn one_line(field: &str, value: &str) -> Result<(), CliError> {
    if value.contains([
        '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
    ]) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            format!("`{field}` is one line and holds a line break"),
        )
        .reason("INVALID_VALUE")
        .field(atip::pointer([field])));
    }
    Ok(())
}

/// One scenario `canon scenarios create` scaffolds: the positional tag and
/// every flag of the single form, or one line of its `--from` NDJSON.
#[derive(Debug, Clone)]
pub struct ScenarioSpec {
    pub tag: ScenarioId,
    pub title: String,
    pub subject: Option<SubjectId>,
    pub lane: Option<String>,
    pub case: Option<String>,
    pub proof: Option<ProofLevel>,
    pub flow: Option<String>,
    pub change: Option<ChangeId>,
    pub feature: Option<PathBuf>,
    pub project: Option<ProjectId>,
}

/// A validated scenario: where it lands and the `@flow:` value it carries.
struct Planned {
    feature_path: PathBuf,
    flow_tag: Option<String>,
    /// The target file's text now (empty when it does not exist yet).
    existing: String,
}

/// A `.feature` file with the scenarios this run appends, not yet written.
struct Pending {
    path: PathBuf,
    content: String,
}

type FlowKey = (Option<String>, Option<String>, String);

/// The validation every `scenarios create` form shares: loaded once per run, so
/// a batch scans the corpus and resolves each flow only once.
struct Planner {
    repo_root: PathBuf,
    roots: Vec<SpecRoot>,
    /// Every `@<id>` tag under each of `roots`, in the same order.
    corpus: Vec<BTreeSet<String>>,
    /// The flow's tag value, or the refusal: the brief is old-format (`true`) or the flow cannot be resolved.
    flows: HashMap<FlowKey, Result<String, (bool, String)>>,
    /// The ledger's decisions on changes and scenarios, read when the first item asks: a run writes `.feature` files only.
    change_states: std::cell::OnceCell<Vec<canon_model::ChangeState>>,
    scenario_states: std::cell::OnceCell<Vec<canon_model::ScenarioState>>,
}

impl Planner {
    fn new(repo_root: &Path) -> Result<Self, CliError> {
        let roots = SyncCtx::from_repo(repo_root)
            .and_then(|ctx| ctx.spec_roots(None))
            .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
        let corpus = roots.iter().map(|root| corpus_tags(&root.root)).collect();
        Ok(Self {
            repo_root: repo_root.to_path_buf(),
            roots,
            corpus,
            flows: HashMap::new(),
            change_states: std::cell::OnceCell::new(),
            scenario_states: std::cell::OnceCell::new(),
        })
    }

    /// Every check a single `scenarios create` makes, in its order; nothing is written.
    fn plan(&mut self, spec: &ScenarioSpec) -> Result<Planned, CliError> {
        let flow_tag = match &spec.flow {
            None => None,
            Some(flow) => {
                // A deferred or dropped change (`canon changes defer|drop`) takes no new flow-tagged scenario (0.42).
                if let Some(error) = spec.change.as_ref().and_then(|change| {
                    let states = self
                        .change_states
                        .get_or_init(|| crate::change_state::local_states(&self.repo_root));
                    crate::change_state::closed_refusal(states, change)
                }) {
                    return Err(error.field("/change"));
                }
                let key = (
                    spec.subject.as_ref().map(|s| s.as_str().to_string()),
                    spec.change.as_ref().map(|c| c.as_str().to_string()),
                    flow.clone(),
                );
                let repo_root = &self.repo_root;
                let found = self
                    .flows
                    .entry(key)
                    .or_insert_with(|| {
                        crate::brief_check::flow_tag_value(
                            repo_root,
                            spec.subject.as_ref(),
                            spec.change.as_ref(),
                            flow,
                        )
                        .map_err(|e| {
                            (
                                matches!(e, crate::brief_check::FlowError::OldFormat { .. }),
                                e.to_string(),
                            )
                        })
                    })
                    .clone();
                Some(found.map_err(|(old, e)| {
                    if old {
                        crate::cli_error::refused(crate::old_briefs::CODE, e).hint(atip::Hint::text("run `canon migrate --json` to preview the rewrite, then the human runs `canon migrate --commit --plan-digest <digest>` when it re-binds an approval; nothing was written")).field("/flow")
                    } else {
                        crate::cli_error::refused("SCAFFOLD_ARGUMENT_INVALID", e).hint(atip::Hint::text("`canon schema scenarios.create` lists the accepted arguments and their forms")).field("/flow")
                    }
                })?)
            }
        };
        for (axis, value) in [
            ("lane", spec.lane.as_deref()),
            ("case", spec.case.as_deref()),
        ] {
            if let Some(value) = value
                && let Some(violation) =
                    crate::subject::enum_membership_violation(&self.repo_root, axis, value)
            {
                return Err(crate::cli_error::refused("SCAFFOLD_ARGUMENT_INVALID", violation).hint(atip::Hint::text("`canon schema scenarios.create` lists the accepted arguments and their forms")).field(atip::pointer([axis])));
            }
        }
        let tag = &spec.tag;

        // Resolve the target `.feature` path FIRST — spec.md's own
        // ordering requirement (design D3): root-membership validation for
        // an explicit `--feature` runs BEFORE the duplicate-tag/target-file
        // checks below.
        let feature_path: PathBuf = match spec.feature.as_deref() {
            None => {
                // D2: the tag-derived default mirrors `run_feature_new`'s
                // own root selection — the SAME [`resolve_spec_root`], so
                // `--project` means one thing across both commands and an
                // unresolvable root is never guessed at.
                let root = resolve_spec_root("canon scenarios create", &self.roots, spec.project.as_ref()).map_err(|msg| crate::cli_error::refused("SPEC_ROOT_REQUIRED", msg).hint(atip::Hint::text("pass --project <id> naming a configured spec root (`specs.roots[]` in canon.yaml)")).field("/project"))?;
                resolve_feature_path(root, tag.area(), tag.surface())
            }
            Some(feature) => {
                if let Some(project) = spec.project.as_ref() {
                    crate::inventory::check_spec_root(&self.roots, project)?;
                }
                let resolved: PathBuf = if feature.is_absolute() {
                    feature.to_path_buf()
                } else {
                    self.repo_root.join(feature)
                };
                if feature
                    .components()
                    .any(|part| part == std::path::Component::ParentDir)
                    || !in_feature_corpus(&resolved, &self.roots)
                {
                    return Err(crate::cli_error::refused("FEATURE_PATH_INVALID", format!("`{}` is no `.feature` file of the `kind=feature/` corpus of a configured `specs.roots[]` entry ({}); nothing was written",
                        resolved.display(),
                        self.roots.iter().map(|r| r.root.display().to_string()).collect::<Vec<_>>().join(", ")
                    )).hint(atip::Hint::text(format!("name a `<root>/kind=feature/area=<area>/<surface>.feature` file, or add its root to {}", crate::served::place("canon.yaml", "canon.yaml")))).field("/feature"));
                }
                resolved
            }
        };
        for root in self
            .roots
            .iter()
            .filter(|root| path_under_root(&feature_path, &root.root))
        {
            if let Err(msg) = refuse_pre_0_17(&self.repo_root, root) {
                return Err(
                    crate::cli_error::refused("LAYOUT_MIGRATION_REQUIRED", msg).hint(
                        atip::Hint::text(crate::served::or(
                            "run `canon migrate` to move the repository to the current layout",
                            "whoever runs the server upgrades the repository",
                        )),
                    ),
                );
            }
        }

        for (root, tags) in self.roots.iter().zip(&self.corpus) {
            if path_under_root(&feature_path, &root.root) {
                let states = self
                    .scenario_states
                    .get_or_init(|| crate::scenario_state::local_states(&self.repo_root));
                if let Some(err) = crate::scenario_state::closed_refusal(states, &root.id, tag) {
                    return Err(err.field("/id"));
                }
            }
            if tags.contains(tag.as_str()) {
                return Err(crate::cli_error::refused("SCENARIO_TAG_EXISTS", format!("`@{}` already exists under spec root `{}` ({}); never a silent duplicate",
                    tag.as_str(),
                    root.id.as_str(),
                    root.root.display()
                )).hint(atip::Hint::text("choose an unused scenario id; `canon inventory sync` refreshes the index of the existing ones")).field("/id"));
            }
        }

        let existing = if feature_path.exists() {
            fs::read_to_string(&feature_path).map_err(|e| crate::read_cause::repo_io_error(format!("failed to read `{}`: {e}", feature_path.display())).hint(atip::Hint::text(crate::served::or("check that the repository is readable from here, or pass --repo <path> for its root", "whoever runs the server checks that its repository is readable"))))?
        } else {
            String::new()
        };
        // Belt-and-suspenders: guard the target file directly too, even
        // when it sits outside every configured spec root — spec.md's own
        // literal duplicate-tag scenario is "runs a second time against a
        // `.feature` file that already carries" the tag, the SAME target
        // file, regardless of corpus-root config.
        if canon_fmt::gherkin::scan(&existing)
            .scenario_ids
            .iter()
            .any(|t| t == tag.as_str())
        {
            return Err(crate::cli_error::refused("SCENARIO_TAG_EXISTS", format!("`@{}` already exists in `{}`; never a silent duplicate", tag.as_str(), feature_path.display())).hint(atip::Hint::text("choose an unused scenario id; `canon inventory sync` refreshes the index of the existing ones")).field("/id"));
        }
        for root in self
            .roots
            .iter()
            .filter(|root| path_under_root(&feature_path, &root.root))
        {
            self.refuse_taken(&root.id, tag)?;
        }
        Ok(Planned {
            feature_path,
            flow_tag,
            existing,
        })
    }

    /// Refuses `tag`, which no `.feature` file declares, when records of spec root `project` name it: a new scenario would
    /// count them as its own (#467). The record index answers that without opening a record; only a refusal reads more.
    fn refuse_taken(&self, project: &ProjectId, tag: &ScenarioId) -> Result<(), CliError> {
        let ledger = canon_gate::GateCtx::from_repo(&self.repo_root).ledger_root;
        let numbers =
            crate::record_scope::of_scenario::numbers(&self.repo_root, &ledger, project, tag)?;
        if numbers.records.is_empty() {
            return Ok(());
        }
        let count = numbers.records.len();
        let kept = crate::scenario_state::records_kept(
            numbers
                .records
                .iter()
                .map(|kind| (*kind, None, tag.as_str())),
            project,
            tag,
        );
        // the surface with its dot, and the two or more digits after it
        let (surface, number) = tag
            .as_str()
            .split_at(tag.as_str().rfind('.').map_or(0, |at| at + 1));
        let states = self
            .scenario_states
            .get_or_init(|| crate::scenario_state::local_states(&self.repo_root));
        let taken: BTreeSet<&str> = numbers
            .taken
            .iter()
            .map(String::as_str)
            .chain(
                states
                    .iter()
                    .filter(|state| &state.project_id == project)
                    .map(|state| state.scenario_id.as_str()),
            )
            .chain(self.corpus.iter().flatten().map(String::as_str))
            .collect();
        let instead = match next_free(surface, number, &taken) {
            Some(free) => format!("create `{free}` instead"),
            None => format!("`{surface}` has no number after this one: pick one that nothing uses"),
        };
        Err(crate::cli_error::refused(
            "SCENARIO_CONFLICT",
            format!(
                "no `.feature` file declares `{}`, but {count} record(s) of spec root `{}` name it (evidence and audits: {}, reviews: {}, divergences: {}): a new scenario would count them as its own, so nothing was written for it",
                tag.as_str(),
                project.as_str(),
                kept.evidence,
                kept.reviews,
                kept.divergences,
            ),
        )
        .reason("NUMBER_HAS_RECORDS")
        .field("/id")
        .hint(atip::Hint::text(format!(
            "{instead}; to bring a removed scenario back, restore its part of the `.feature` file from git, and it keeps its records"
        ))))
    }
}

/// The first number after `number` that `surface` (with its dot) has free of `taken`, at the width of `number`; `None` past
/// the last one a `u64` counts.
fn next_free(surface: &str, number: &str, taken: &BTreeSet<&str>) -> Option<String> {
    let mut next: u64 = number.parse().ok()?;
    loop {
        next = next.checked_add(1)?;
        let id = format!("{surface}{next:0width$}", width = number.len());
        if !taken.contains(id.as_str()) {
            return Some(id);
        }
    }
}

/// Append `spec`'s block to its file's pending content, starting the
/// file's `Feature:` header when it is new (task 5.1). No
/// `--feature-title` flag exists on this command — `<area> <surface>`
/// space-joined mirrors the one hand-authored fixture in this workspace.
fn stage(pending: &mut Vec<Pending>, planned: Planned, spec: &ScenarioSpec, prov_line: &str) {
    let axes = ScenarioAxes {
        subject: spec.subject.as_ref().map(SubjectId::as_str),
        lane: spec.lane.as_deref(),
        case: spec.case.as_deref(),
        proof: spec.proof.map(ProofLevel::as_str),
        flow: planned.flow_tag.as_deref(),
    };
    let at = if let Some(at) = pending.iter().position(|p| p.path == planned.feature_path) {
        at
    } else {
        let content = if planned.existing.trim().is_empty() {
            format!(
                "Feature: {} {}\n{prov_line}\n",
                spec.tag.area(),
                spec.tag.surface()
            )
        } else {
            planned.existing
        };
        pending.push(Pending {
            path: planned.feature_path,
            content,
        });
        pending.len() - 1
    };
    pending[at].content = append_scenario_block(
        &pending[at].content,
        spec.tag.as_str(),
        &spec.title,
        prov_line,
        axes,
    );
}

/// Write every pending file, creating its directory. Every target is checked
/// before the first write, so an unwritable one refuses with nothing written.
fn write_pending(pending: &[Pending]) -> Result<(), CliError> {
    for file in pending {
        crate::write_mode::check_writable(&file.path)
            .map_err(|e| crate::write_mode::unwritable(&file.path, &e))?;
    }
    for file in pending {
        if let Some(parent) = file.path.parent() {
            fs::create_dir_all(parent).map_err(|e| crate::cli_error::refused("WRITE_FAILED", format!("failed to create `{}`: {e}", parent.display())).hint(atip::Hint::text(crate::served::operators("check that the path is writable and the disk has room, then run the command again"))))?;
        }
        fs::write(&file.path, &file.content).map_err(|e| {
            crate::cli_error::refused(
                "WRITE_FAILED",
                format!("failed to write `{}`: {e}", file.path.display()),
            )
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
        })?;
    }
    Ok(())
}

/// What `canon scenarios create` says about the `# canon: {...}` lines it
/// writes (#64): filling in the scenario must not drop them, or
/// `canon inventory sync` aborts on `missing-provenance`. Human output
/// prints it; `--json` carries it as `meta.note`.
const PROVENANCE_NOTE: &str = "keep the `# canon: {...}` provenance lines when you fill in the scenario: one right after `Feature:` and one above the scenario's tags; without them `canon inventory sync` aborts on missing-provenance";

/// `canon scenarios create --id <tag>`: the scenario written.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioNewReport<'a> {
    /// The created item's id: the scenario id.
    pub id: &'a str,
    pub scenario_id: &'a str,
    /// The feature file it was written to.
    pub feature: String,
    /// What to keep when the stub is filled in: the `# canon: {...}` provenance lines.
    pub note: &'static str,
}

impl Report for ScenarioNewReport<'_> {
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// `canon features create`: the feature file created.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FeatureNewReport<'a> {
    /// The created item's id: `<area>.<surface>`.
    pub id: String,
    pub feature: String,
    /// The command that adds its first scenario.
    pub next: &'a str,
}

impl Report for FeatureNewReport<'_> {
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// `canon scenarios create --id <tag> --title <label> [--feature <path>]
/// [--project <id>]` (task 5.1; s19 `derived-validated-scenario-feature`
/// makes `--feature` optional, design D1-D3). Returns the process exit
/// code: `0` on a successful append/create, `2` on a refused
/// invocation — a `specs.roots[]` config fault, a spec root
/// [`resolve_spec_root`] cannot pin down when `--feature` is omitted
/// (design D2), an explicit `--feature` path resolving outside every
/// configured root (design D3), a target root still on the pre-0.17
/// layout (0.17 D1), or `tag` already existing somewhere in
/// the target feature corpus — with ZERO bytes written either way,
/// mirroring `canon reviews scenario`'s own
/// refusal-exits-`2`/nothing-written convention
/// (`crate::review::run_add`).
///
/// `spec.project` is `--project <id>`: which configured `specs.roots[]`
/// entry the DERIVED path lands under, selected by the root's `id`
/// exactly as [`run_feature_new`] selects it ([`resolve_spec_root`]).
pub fn run_scenario_new(
    repo: &Path,
    spec: &ScenarioSpec,
    actor: &Actor,
    at: DateTime<Utc>,
    json: bool,
) -> u8 {
    let repo_root = resolve_repo_root(repo);
    let planned = match Planner::new(&repo_root).and_then(|mut planner| planner.plan(spec)) {
        Ok(planned) => planned,
        Err(e) => return e.emit("canon scenarios create", json),
    };
    let feature_path = planned.feature_path.clone();
    let mut pending = Vec::new();
    stage(&mut pending, planned, spec, &provenance_line(at, actor));
    if let Err(e) = write_pending(&pending) {
        return e.emit("canon scenarios create", json);
    }
    let tag = &spec.tag;
    crate::say!(
        json,
        "canon scenarios create: wrote `@{}` to {} — {}",
        tag.as_str(),
        crate::served::text_at(&repo_root, &feature_path),
        crate::write_mode::DIRECT
    );
    crate::say!(json, "canon scenarios create: {PROVENANCE_NOTE}");
    let scope = crate::next::Scope::Scenarios(vec![tag.as_str().to_string()]);
    crate::next::finish(
        &repo_root,
        "scenarios create",
        &scope,
        false,
        json,
        &ScenarioNewReport {
            id: tag.as_str(),
            scenario_id: tag.as_str(),
            feature: feature_path.display().to_string(),
            note: PROVENANCE_NOTE,
        },
    );
    0
}

/// `canon features create --id <area>.<surface> --title <label> [--project
/// <id>]` (task 5.2). Returns the process exit code: `0` on a fresh
/// file written, `2` on a refused invocation (a `specs.roots[]` config
/// fault, a spec root [`resolve_spec_root`] cannot pin down — a
/// multi-root config with no `--project <id>`, or a `--project` naming
/// no configured entry — a root still on the pre-0.17 layout (0.17
/// D1), or the target file already existing). Uses `create_new` (atomic create-fails-if-exists), never
/// a check-then-write race, so the existing file's bytes are UNTOUCHED
/// in every refusal case. The path is derived via
/// [`resolve_feature_path`] (s19 design D1) — the SAME
/// `kind=feature/area=<area>/<surface>.feature` layout
/// `canon_model::family::FamilyKind::Feature::layout_descriptor`
/// declares and `canon-fmt`/`canon inventory sync` already validate
/// against.
///
/// The written stub is a `Feature:` header + `# canon:` provenance with
/// ZERO scenarios (spec: "a starting point for subsequent `canon
/// scenarios create` calls"). An empty feature is not yet a valid corpus
/// entry, so `canon format`'s feature resolver flags it (no
/// `@<area>.<surface>.<nn>` tag to derive `area` from) until the first
/// `canon scenarios create` against this file adds one — success prints a
/// next-step hint naming the exact invocation that closes that gap
/// (s19 `wip-feature-stub-class`, design D4); the
/// `corpus-authoring-scaffold` spec deliberately ties the fmt-clean
/// round-trip to `scenarios create`'s output, never this bare stub.
///
/// `project` is `--project <id>`, naming which configured
/// `specs.roots[]` entry to scaffold under by that entry's `id`. By
/// id, not by directory: the id is the operator's own handle on the
/// root and is what becomes the `project_id` key of every record
/// `canon inventory sync` later derives from this file, whereas a
/// directory-shaped override would stamp
/// `crate::inventory::default_root_id()` over the configured id and
/// mis-key the corpus — that override is `canon inventory sync
/// --spec-root`'s separate contract, not this command's
/// ([`resolve_spec_root`]).
pub fn run_feature_new(
    repo: &Path,
    area_surface: &AreaSurface,
    title: &str,
    project: Option<&ProjectId>,
    actor: &Actor,
    at: DateTime<Utc>,
    json: bool,
) -> u8 {
    let repo_root = resolve_repo_root(repo);
    let roots = match SyncCtx::from_repo(&repo_root).and_then(|ctx| ctx.spec_roots(None)) {
        Ok(roots) => roots,
        Err(e) => {
            return crate::read_cause::config_error(e.to_string())
                .emit("canon features create", json);
        }
    };
    let root = match resolve_spec_root("canon features create", &roots, project) {
        Ok(root) => root,
        Err(msg) => {
            return crate::cli_error::refused("SPEC_ROOT_REQUIRED", msg).hint(atip::Hint::text("pass --project <id> naming a configured spec root (`specs.roots[]` in canon.yaml)")).emit("canon features create", json);
        }
    };

    if let Err(msg) = refuse_pre_0_17(&repo_root, root) {
        return crate::cli_error::refused("LAYOUT_MIGRATION_REQUIRED", msg)
            .hint(atip::Hint::text(crate::served::or(
                "run `canon migrate` to move the repository to the current layout",
                "whoever runs the server upgrades the repository",
            )))
            .emit("canon features create", json);
    }

    let feature_path = resolve_feature_path(root, &area_surface.area, &area_surface.surface);
    // The next-step hint below must be an invocation that actually
    // RUNS (design D4 calls it "the exact invocation that closes that
    // gap"), so it carries `--project` exactly when a bare `canon
    // scenarios create` would refuse for ambiguity — echoing the root just
    // resolved rather than making the operator re-derive it.
    let project_hint = if roots.len() > 1 {
        format!(" --project {}", root.id.as_str())
    } else {
        String::new()
    };

    if !feature_path.exists()
        && let Some(code) =
            crate::write_mode::refuse_unwritable(&[&feature_path], "canon features create", json)
    {
        return code;
    }
    if let Some(parent) = feature_path.parent()
        && let Err(e) = fs::create_dir_all(parent)
    {
        return crate::cli_error::refused(
            "WRITE_FAILED",
            format!("failed to create `{}`: {e}", parent.display()),
        )
        .hint(atip::Hint::text(crate::served::operators(
            "check that the path is writable and the disk has room, then run the command again",
        )))
        .emit("canon features create", json);
    }

    let content = format!("Feature: {title}\n{}\n", provenance_line(at, actor));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&feature_path)
    {
        Ok(mut file) => match file.write_all(content.as_bytes()) {
            Ok(()) => {
                let next = format!(
                    "canon scenarios create --id {}.{}.01 --title '<label>'{project_hint} [--feature <path>]",
                    area_surface.area, area_surface.surface
                );
                crate::say!(
                    json,
                    "canon features create: wrote {} — {}",
                    crate::served::text_at(&repo_root, &feature_path),
                    crate::write_mode::DIRECT
                );
                crate::say!(
                    json,
                    "canon features create: next: `{next}` to make it fmt-clean"
                );
                if json {
                    let step = crate::status::NextStep {
                        command: next.clone(),
                        why:
                            "the stub holds no scenario yet, so it is not fmt-clean; add the first"
                                .into(),
                        actor: crate::status::StepActor::Agent,
                        role: Some(crate::role::Role::Planner),
                    };
                    crate::json_out::data_with_next(
                        "features create",
                        &FeatureNewReport {
                            id: format!("{}.{}", area_surface.area, area_surface.surface),
                            feature: feature_path.display().to_string(),
                            next: &next,
                        },
                        &crate::next::After::fixed(vec![step]),
                    );
                }
                0
            }
            Err(e) => crate::cli_error::refused(
                "WRITE_FAILED",
                format!("failed to write `{}`: {e}", feature_path.display()),
            )
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit("canon features create", json),
        },
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => crate::cli_error::refused(
            "FEATURE_EXISTS",
            format!(
                "`{}` already exists; never overwriting an existing feature file",
                feature_path.display()
            ),
        )
        .hint(atip::Hint::text(format!(
            "choose another area.surface, or edit the existing feature file{}",
            crate::served::or("", " (`canon texts list` names its id)")
        )))
        .emit("canon features create", json),
        Err(e) => crate::cli_error::refused(
            "WRITE_FAILED",
            format!("failed to create `{}`: {e}", feature_path.display()),
        )
        .hint(atip::Hint::text(crate::served::operators(
            "check that the path is writable and the disk has room, then run the command again",
        )))
        .emit("canon features create", json),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_offered_is_the_first_free_one_after_and_none_is_after_the_last() {
        let taken = BTreeSet::from(["a.b.02"]);
        assert_eq!(next_free("a.b.", "01", &taken).as_deref(), Some("a.b.03"));
        assert_eq!(next_free("a.b.", &u64::MAX.to_string(), &taken), None);
        assert_eq!(next_free("a.b.", "99999999999999999999", &taken), None);
    }

    #[test]
    fn the_value_parsers_refuse_in_their_old_words() {
        parse_area_surface("a.b.c").unwrap_err();
        AreaSurface::parse("A.b").unwrap_err();
        parse_lane_slug("Bad_Lane").unwrap_err();
        parse_scenario_tag("nope").unwrap_err();
    }

    #[test]
    fn area_surface_parses_a_well_formed_two_segment_tag() {
        let parsed = AreaSurface::parse("world.hotdeal").unwrap();
        assert_eq!(
            parsed,
            AreaSurface {
                area: "world".to_string(),
                surface: "hotdeal".to_string()
            }
        );
    }

    #[test]
    fn area_surface_rejects_a_three_segment_scenario_id_shaped_string() {
        AreaSurface::parse("world.hotdeal.42").unwrap_err();
    }

    #[test]
    fn area_surface_rejects_an_empty_segment() {
        AreaSurface::parse("world.").unwrap_err();
        AreaSurface::parse(".hotdeal").unwrap_err();
    }

    fn actor() -> Actor {
        Actor::new_unattributed("test-actor")
    }

    #[test]
    fn area_surface_rejects_uppercase_or_underscore() {
        AreaSurface::parse("World.hotdeal").unwrap_err();
        AreaSurface::parse("world.hot_deal").unwrap_err();
    }

    #[test]
    fn parse_scenario_tag_strips_a_single_leading_at_and_matches_the_bare_form() {
        let at_prefixed = parse_scenario_tag("@story.x.01").unwrap();
        let bare = parse_scenario_tag("story.x.01").unwrap();
        assert_eq!(at_prefixed, bare);
    }

    #[test]
    fn parse_scenario_tag_rejects_a_malformed_tag_with_or_without_the_at_prefix() {
        parse_scenario_tag("@Story.X.01").unwrap_err();
        parse_scenario_tag("Story.X.01").unwrap_err();
    }

    #[test]
    fn parse_scenario_tag_rejects_a_double_at_prefix() {
        parse_scenario_tag("@@story.x.01").unwrap_err();
    }

    #[test]
    fn append_scenario_block_inserts_exactly_one_blank_line_regardless_of_existing_trailing_newlines()
     {
        let prov = "  # canon: {}";
        let no_trailing = "Feature: x";
        let one_trailing = "Feature: x\n";
        let blank_trailing = "Feature: x\n\n";
        let expected = "Feature: x\n\n  # canon: {}\n  @a.b.01\n  Scenario: t\n    Given a step\n";
        assert_eq!(
            append_scenario_block(no_trailing, "a.b.01", "t", prov, ScenarioAxes::default()),
            expected
        );
        assert_eq!(
            append_scenario_block(one_trailing, "a.b.01", "t", prov, ScenarioAxes::default()),
            expected
        );
        assert_eq!(
            append_scenario_block(blank_trailing, "a.b.01", "t", prov, ScenarioAxes::default()),
            expected
        );
    }

    #[test]
    fn axis_tags_are_written_subject_lane_case_flow_above_the_id_tag() {
        let axes = ScenarioAxes {
            subject: Some("cart"),
            lane: Some("behavior"),
            case: Some("failure"),
            proof: Some("live"),
            flow: Some("add-cart.F1"),
        };
        let out = append_scenario_block("Feature: x\n", "a.b.01", "t", "  # canon: {}", axes);
        assert!(out.ends_with("  @subject:cart\n  @lane:behavior\n  @case:failure\n  @proof:live\n  @flow:add-cart.F1\n  @a.b.01\n  Scenario: t\n    Given a step\n"), "{out}");
    }

    /// `<n>` configured roots, ids `p0..p<n-1>`, each under its own
    /// `specs-p<i>/` directory — the multi-root config these commands
    /// used to refuse outright, built here rather than read off the
    /// workspace's own `canon.yaml` so the tests pin the RULE, not this
    /// repo's current root count.
    fn repo_with_spec_roots(n: usize) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let mut yaml = String::from("specs:\n  roots:\n");
        for i in 0..n {
            yaml.push_str(&format!("    - id: p{i}\n      root: specs-p{i}\n"));
        }
        fs::write(dir.path().join("canon.yaml"), yaml).unwrap();
        dir
    }

    fn spec_roots_of(dir: &tempfile::TempDir) -> Vec<SpecRoot> {
        SyncCtx::from_repo(dir.path())
            .unwrap()
            .spec_roots(None)
            .unwrap()
    }

    fn project(id: &str) -> ProjectId {
        ProjectId::parse(id).unwrap()
    }

    const AT: &str = "2026-01-02T03:04:05Z";

    fn at() -> DateTime<Utc> {
        AT.parse().unwrap()
    }

    #[test]
    fn resolve_spec_root_takes_the_lone_configured_root_when_no_project_is_given() {
        let dir = repo_with_spec_roots(1);
        let roots = spec_roots_of(&dir);
        let picked = resolve_spec_root("canon features create", &roots, None).unwrap();
        assert_eq!(picked.id.as_str(), "p0");
    }

    #[test]
    fn resolve_spec_root_selects_a_named_project_at_any_root_count() {
        // Rule 2 is NOT conditioned on ambiguity: naming the only root
        // explicitly is as valid as naming one among several, so a
        // script can always pass `--project` regardless of how many
        // roots the repo it runs against happens to configure.
        let one = repo_with_spec_roots(1);
        let one_roots = spec_roots_of(&one);
        assert_eq!(
            resolve_spec_root("canon features create", &one_roots, Some(&project("p0")))
                .unwrap()
                .id
                .as_str(),
            "p0"
        );

        let three = repo_with_spec_roots(3);
        let three_roots = spec_roots_of(&three);
        assert_eq!(
            resolve_spec_root("canon features create", &three_roots, Some(&project("p1")))
                .unwrap()
                .id
                .as_str(),
            "p1"
        );
    }

    #[test]
    fn resolve_spec_root_refuses_a_project_id_no_configured_root_carries_and_lists_the_ones_that_exist()
     {
        let dir = repo_with_spec_roots(2);
        let roots = spec_roots_of(&dir);
        let err =
            resolve_spec_root("canon features create", &roots, Some(&project("nope"))).unwrap_err();
        assert!(err.contains("`--project nope`"), "{err}");
        assert!(err.contains("configured ids: p0, p1"), "{err}");
    }

    #[test]
    fn resolve_spec_root_refuses_an_ambiguous_multi_root_config_and_names_the_flag_that_fixes_it() {
        let dir = repo_with_spec_roots(2);
        let roots = spec_roots_of(&dir);
        let err = resolve_spec_root("canon features create", &roots, None).unwrap_err();
        assert!(err.contains("ids: p0, p1"), "{err}");
        assert!(err.contains("pass `--project <id>`"), "{err}");
        assert!(err.contains("`canon features create`"), "{err}");
    }

    #[test]
    fn feature_new_still_writes_under_the_lone_configured_root_with_no_project_flag() {
        // The single-root repo never has to learn the flag exists.
        let dir = repo_with_spec_roots(1);
        let surface = AreaSurface::parse("world.hotdeal").unwrap();
        assert_eq!(
            run_feature_new(
                dir.path(),
                &surface,
                "Hot deals",
                None,
                &actor(),
                at(),
                false
            ),
            0
        );
        assert!(
            dir.path()
                .join("specs-p0/kind=feature/area=world/hotdeal.feature")
                .is_file()
        );
    }

    #[test]
    fn feature_new_writes_under_the_project_named_root_when_several_are_configured() {
        let dir = repo_with_spec_roots(2);
        let surface = AreaSurface::parse("world.hotdeal").unwrap();
        assert_eq!(
            run_feature_new(
                dir.path(),
                &surface,
                "Hot deals",
                Some(&project("p1")),
                &actor(),
                at(),
                false
            ),
            0
        );
        assert!(
            dir.path()
                .join("specs-p1/kind=feature/area=world/hotdeal.feature")
                .is_file()
        );
        assert!(
            !dir.path().join("specs-p0").exists(),
            "the unnamed root must be left entirely alone"
        );
    }

    #[test]
    fn feature_new_refuses_an_unknown_project_id_with_zero_bytes_written() {
        let dir = repo_with_spec_roots(2);
        let surface = AreaSurface::parse("world.hotdeal").unwrap();
        assert_eq!(
            run_feature_new(
                dir.path(),
                &surface,
                "Hot deals",
                Some(&project("p9")),
                &actor(),
                at(),
                false
            ),
            2
        );
        assert!(!dir.path().join("specs-p0").exists());
        assert!(!dir.path().join("specs-p1").exists());
    }

    #[test]
    fn feature_new_refuses_several_configured_roots_with_no_project_flag() {
        let dir = repo_with_spec_roots(2);
        let surface = AreaSurface::parse("world.hotdeal").unwrap();
        assert_eq!(
            run_feature_new(
                dir.path(),
                &surface,
                "Hot deals",
                None,
                &actor(),
                at(),
                false
            ),
            2
        );
        assert!(!dir.path().join("specs-p0").exists());
        assert!(!dir.path().join("specs-p1").exists());
    }
}
