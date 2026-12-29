//! `canon roadmap check` and `canon gate check` / `canon status` integration (0.60 F1 & F2), and the state of each milestone
//! (`canon milestones`, [`milestones`]).

pub(crate) mod count;
mod document;
pub(crate) mod membership;
pub(crate) mod milestones;
pub mod status_check;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::LazyLock;

use canon_gate::spec_coverage::latest_subjects;
use canon_gate::{FailureClass, GateContext, Violation};
use canon_model::files::canon_yaml::RoadmapSection;
use canon_policy::SchemaRegistry;
use chrono::{NaiveDate, Utc};
use regex::Regex;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::cli_error::{refused, CliError, CliErrorExt};
use crate::context::resolve_repo_root;
use crate::gate::checked_ctx;
use crate::works::compare::ItemRef;

/// The form of one entry of a milestone's `design`, agreed with the other readers of the file: a path ending in `.md`,
/// with no `:`, no white space and no `.`, `..` or empty folder, and optionally `#<section>`.
pub(crate) const DESIGN_PATTERN: &str =
    r"^(\.?[^./:#\s][^/:#\s]*/)*\.?[^./:#\s][^/:#\s]*\.md(#\S+)?$";

/// Whether `text` is an entry of `design` ([`DESIGN_PATTERN`]).
pub(crate) fn is_design_ref(text: &str) -> bool {
    static DESIGN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(DESIGN_PATTERN).expect("the design pattern compiles"));
    DESIGN.is_match(text)
}

/// Health state of `spec/roadmap.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RoadmapHealth {
    Ok,
    Invalid,
    Missing,
}

/// Health state of the status snapshot `roadmap.status_path` names; `disabled` when it names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum StatusHealth {
    Fresh,
    Stale,
    Broken,
    Missing,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViolationKind {
    Config,
    Missing,
    Schema,
    Stale,
    Drift,
}

/// One structured diagnostic produced by `canon roadmap check`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoadmapViolation {
    pub code: String,
    pub path: String,
    pub message: String,
    #[serde(skip)]
    pub(crate) kind: ViolationKind,
}

/// Output payload of `canon roadmap check --json`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoadmapCheckReport {
    pub ok: bool,
    pub roadmap_health: RoadmapHealth,
    pub status_health: StatusHealth,
    pub milestones: usize,
    pub violations: Vec<RoadmapViolation>,
    /// The linked works canon could not look up here; none of them is a violation.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_checked: Vec<RoadmapUnchecked>,
    /// What canon tells and does not fail for: a `design` entry whose document or section is not found.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub advisories: Vec<RoadmapAdvisory>,
}

impl crate::reports::Report for RoadmapCheckReport {
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// One thing `canon roadmap check` tells without failing.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RoadmapAdvisory {
    pub code: String,
    pub path: String,
    pub message: String,
}

/// An id of the roadmap that was not looked up, and why.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RoadmapUnchecked {
    pub path: String,
    pub message: String,
}

/// Compact roadmap summary embedded in `canon status --json` when `roadmap:` is configured.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoadmapStatusSummary {
    pub roadmap_health: RoadmapHealth,
    pub status_health: StatusHealth,
    pub milestones: usize,
    pub violations_count: usize,
}

/// The default roadmap path inside `.canon/` used when `canon.yaml` omits `roadmap:`.
pub(crate) const DEFAULT_CANON_ROADMAP_PATH: &str = ".canon/roadmap.json";

/// Whether `.canon/roadmap.json` is present in `repo` (or is an invalid entry at that path).
fn has_default_canon_roadmap(repo: &Path) -> bool {
    !matches!(
        resolve_contained_file(repo, Path::new(DEFAULT_CANON_ROADMAP_PATH)),
        Ok(None)
    )
}

/// Default `RoadmapSection` pointing at `.canon/roadmap.json` with `require_present: false` and no `status_path`.
fn default_canon_roadmap_section() -> RoadmapSection {
    RoadmapSection {
        path: PathBuf::from(DEFAULT_CANON_ROADMAP_PATH),
        ..RoadmapSection::default()
    }
}

/// Load the effective `roadmap:` configuration for `repo`.
/// Returns `Ok(Some(section))` when `canon.yaml` declares `roadmap:`, or when `canon.yaml` omits
/// `roadmap:` and `.canon/roadmap.json` exists (resolved with `require_present: false` and
/// `status_path: None`). Returns `Ok(None)` when `canon.yaml` omits `roadmap:` and
/// `.canon/roadmap.json` is absent. Fails closed (`Err(CONFIG_INVALID)`) when `roadmap:` is
/// present in `canon.yaml` but malformed or violates path constraints.
pub(crate) fn load_effective_roadmap_section(
    repo: &Path,
) -> Result<Option<RoadmapSection>, CliError> {
    if let Some(section) = load_roadmap_section(repo)? {
        return Ok(Some(section));
    }
    if has_default_canon_roadmap(repo) {
        return Ok(Some(default_canon_roadmap_section()));
    }
    Ok(None)
}

/// Validate the roadmap document at repo-relative `path` using the same schema, link, and cycle
/// checks as `canon roadmap check`. Returns formatted violation strings (empty when the file is
/// absent or valid).
pub(crate) fn validate_roadmap_path(repo: &Path, path: &str) -> Result<Vec<String>, CliError> {
    let ctx = checked_ctx(repo)?;
    let registry = SchemaRegistry::load();
    let now = Utc::now();
    let mut gate_context = GateContext::load(ctx, &registry, now)
        .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
    crate::inventory::overlay_stale_index(&mut gate_context);
    let cfg = RoadmapSection {
        path: PathBuf::from(path),
        status_path: None,
        require_present: false,
        ..RoadmapSection::default()
    };
    let report = evaluate(repo, &gate_context, &cfg, false, false);
    Ok(report
        .violations
        .into_iter()
        .map(|v| format!("{}: {} ({})", v.code, v.message, v.path))
        .collect())
}

/// Load `roadmap:` from `canon.yaml` if the key is present.
/// Returns `Ok(None)` when `canon.yaml` is absent or omits `roadmap:`.
/// Fails closed (`Err(CONFIG_INVALID)`) when `roadmap:` is present but malformed or violates path constraints.
pub(crate) fn load_roadmap_section(repo: &Path) -> Result<Option<RoadmapSection>, CliError> {
    let manifest = repo.join("canon.yaml");
    if !manifest.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&manifest)
        .map_err(|e| refused("CONFIG_UNAVAILABLE", format!("cannot read canon.yaml: {e}")))?;
    let doc: serde_yaml::Value = serde_yaml::from_str(&raw).map_err(|e| {
        refused(
            "CONFIG_INVALID",
            format!("canon.yaml is not valid YAML: {e}"),
        )
        .reason("ROADMAP")
    })?;
    let Some(mapping) = doc.as_mapping() else {
        return Ok(None);
    };
    let Some(section_val) = mapping.get(serde_yaml::Value::String("roadmap".to_string())) else {
        return Ok(None);
    };
    if section_val.is_null() {
        return Err(refused(
            "CONFIG_INVALID",
            "`roadmap:` in canon.yaml must be a mapping (use `roadmap: {}` for defaults)",
        )
        .reason("ROADMAP"));
    }
    let section: RoadmapSection = serde_yaml::from_value(section_val.clone()).map_err(|e| {
        refused(
            "CONFIG_INVALID",
            format!("invalid `roadmap:` section in canon.yaml: {e}"),
        )
        .reason("ROADMAP")
    })?;
    validate_roadmap_config(&section)?;
    Ok(Some(section))
}

fn validate_roadmap_config(cfg: &RoadmapSection) -> Result<(), CliError> {
    validate_rel_path(&cfg.path, "roadmap.path")?;
    if let Some(status_path) = &cfg.status_path {
        validate_rel_path(status_path, "roadmap.status_path")?;
    }
    if cfg.max_status_age_hours == 0 {
        return Err(refused(
            "CONFIG_INVALID",
            "`roadmap.max_status_age_hours` must be at least 1",
        )
        .reason("ROADMAP"));
    }
    for (idx, entry) in cfg.status_self_files.iter().enumerate() {
        validate_rel_path(
            Path::new(entry),
            &format!("roadmap.status_self_files[{idx}]"),
        )?;
    }
    Ok(())
}

fn validate_rel_path(path: &Path, field: &str) -> Result<(), CliError> {
    let text = path.to_string_lossy();
    if text.trim().is_empty()
        || text.contains('\0')
        || text.contains('\n')
        || text.contains('\r')
        || path.is_absolute()
    {
        return Err(refused(
            "CONFIG_INVALID",
            format!("`{field}` must be a clean repository-relative path, got `{text}`"),
        )
        .reason("ROADMAP"));
    }
    for comp in path.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(refused(
                "CONFIG_INVALID",
                format!("`{field}` must not escape the repository root (`{text}`)"),
            )
            .reason("ROADMAP"));
        }
    }
    Ok(())
}

/// Resolve a repo-relative file path strictly inside the canonical repository root.
/// Returns `Ok(None)` when the path does not exist; returns `Err(message)` on broken or escaping symlinks or directories.
pub(crate) fn resolve_contained_file(repo: &Path, rel: &Path) -> Result<Option<PathBuf>, String> {
    let canon_repo = repo
        .canonicalize()
        .map_err(|e| format!("cannot canonicalize repository root: {e}"))?;
    let full = repo.join(rel);
    match std::fs::symlink_metadata(&full) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot inspect `{}`: {e}", rel.display())),
        Ok(_) => {}
    }
    let canon_file = full.canonicalize().map_err(|e| {
        format!(
            "`{}` cannot be resolved (broken symlink or unreadable path): {e}",
            rel.display()
        )
    })?;
    if !canon_file.starts_with(&canon_repo) {
        return Err(format!(
            "`{}` resolves outside the repository root",
            rel.display()
        ));
    }
    if !canon_file.is_file() {
        return Err(format!("`{}` is not a regular file", rel.display()));
    }
    Ok(Some(canon_file))
}

/// The text of the product file at `rel`: the named commit's on a server ([`crate::git_rev::committed_file`]), else that of
/// the working tree ([`resolve_contained_file`]). `Ok(None)` when there is none; `Err(message)` for a path that is no file
/// inside the repository; the inner error when it is there and does not read.
pub(crate) fn contained_text(
    repo: &Path,
    rel: &Path,
) -> Result<Option<std::io::Result<String>>, String> {
    let name = normalize_rel_str(rel);
    let committed = crate::git_rev::committed_file(repo, &name)
        .map_err(|e| format!("`{name}` cannot be read: {e}"))?;
    if let Some(bytes) = committed {
        return Ok(Some(String::from_utf8(bytes).map_err(|e| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, e)
        })));
    }
    Ok(resolve_contained_file(repo, rel)?.map(canon_store::eio::read_to_string))
}

/// Normalize a repo-relative path to forward slashes without a leading `./`.
pub(crate) fn normalize_rel_str(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    s.strip_prefix("./").unwrap_or(&s).to_string()
}

/// Entrypoint for `canon roadmap check`.
pub fn run_check(repo: &Path, strict: bool, json: bool) -> ExitCode {
    let repo = resolve_repo_root(repo);
    crate::legacy::announce(&repo);
    let (cfg, configured) = match load_roadmap_section(&repo) {
        Ok(Some(section)) => (section, true),
        Ok(None) if has_default_canon_roadmap(&repo) => (default_canon_roadmap_section(), false),
        Ok(None) => (RoadmapSection::default(), false),
        Err(e) => return ExitCode::from(e.emit("roadmap check", json)),
    };
    let ctx = match checked_ctx(&repo) {
        Ok(ctx) => ctx,
        Err(e) => return ExitCode::from(e.emit("roadmap check", json)),
    };
    let registry = SchemaRegistry::load();
    let now = Utc::now();
    let mut gate_context = match GateContext::load(ctx, &registry, now) {
        Ok(gc) => gc,
        Err(e) => {
            return ExitCode::from(
                crate::read_cause::repo_error(e.to_string()).emit("roadmap check", json),
            );
        }
    };
    crate::inventory::overlay_stale_index(&mut gate_context);

    // The roadmap `canon.yaml` names is what this command was asked about: without its file there is nothing to answer ok for.
    let report = evaluate(&repo, &gate_context, &cfg, strict, configured);
    if !json {
        println!(
            "roadmap: {:?} ({} milestone(s)), status: {:?}",
            report.roadmap_health, report.milestones, report.status_health
        );
        for v in &report.violations {
            println!("  [{}] {}: {}", v.code, v.path, v.message);
        }
        for unchecked in &report.not_checked {
            println!("  not checked: {}: {}", unchecked.path, unchecked.message);
        }
        for told in &report.advisories {
            println!(
                "  advisory: [{}] {}: {}",
                told.code, told.path, told.message
            );
        }
    }
    if report.ok {
        if json {
            crate::json_out::data("roadmap check", &report);
        }
        return ExitCode::SUCCESS;
    }
    ExitCode::from(
        crate::cli_error::failed(
            "ROADMAP_CHECK_FAILED",
            format!("{} violation(s)", report.violations.len()),
        )
        .hint(atip::Hint::text(
            "fix each violation named in data.violations, then run `canon roadmap check` again",
        ))
        .emit_with_data("canon roadmap check", json, &report),
    )
}

/// Violations contributed to `canon gate check` when `canon.yaml` declares `roadmap:` or `.canon/roadmap.json` exists.
pub(crate) fn gate_violations(repo: &Path, ctx: &GateContext) -> Vec<Violation> {
    let cfg = match load_effective_roadmap_section(repo) {
        Ok(None) => return Vec::new(),
        Ok(Some(section)) => section,
        Err(e) => {
            return vec![Violation::new(
                FailureClass::MalformedEvidence,
                "roadmap",
                format!(
                    "canon.yaml `roadmap:` configuration is invalid: {}{}",
                    e.message(),
                    crate::served::within("canon.yaml")
                ),
            )];
        }
    };
    let report = evaluate(repo, ctx, &cfg, false, false);
    report
        .violations
        .into_iter()
        .map(|v| {
            let class = match v.kind {
                ViolationKind::Missing => FailureClass::UncoveredCell,
                ViolationKind::Stale | ViolationKind::Drift => FailureClass::StaleEvidence,
                ViolationKind::Config | ViolationKind::Schema => FailureClass::MalformedEvidence,
            };
            Violation::new(class, v.path, format!("{}: {}", v.code, v.message))
        })
        .collect()
}

/// Compact summary for `canon status` when `canon.yaml` declares `roadmap:` or `.canon/roadmap.json` exists.
pub(crate) fn status_summary(repo: &Path, ctx: &GateContext) -> Option<RoadmapStatusSummary> {
    match load_effective_roadmap_section(repo) {
        Ok(None) => None,
        Ok(Some(cfg)) => {
            let report = evaluate(repo, ctx, &cfg, false, false);
            Some(RoadmapStatusSummary {
                roadmap_health: report.roadmap_health,
                status_health: report.status_health,
                milestones: report.milestones,
                violations_count: report.violations.len(),
            })
        }
        Err(_) => Some(RoadmapStatusSummary {
            roadmap_health: RoadmapHealth::Invalid,
            status_health: StatusHealth::Broken,
            milestones: 0,
            violations_count: 1,
        }),
    }
}

/// The path of the roadmap `canon.yaml` names whose file is missing, where `gate check` passes it
/// (no `require_present`).
pub(crate) fn missing_unrequired(repo: &Path) -> Option<String> {
    // A section that does not load is a violation of the gate's own ([`gate_violations`]).
    let cfg = load_roadmap_section(repo).ok()??;
    let missing =
        !cfg.require_present && matches!(resolve_contained_file(repo, &cfg.path), Ok(None));
    missing.then(|| normalize_rel_str(&cfg.path))
}

/// Evaluate `spec/roadmap.json` (F1) and `spec/status.json` (F2) against git and the canon ledger. A missing roadmap file
/// is a violation where `require_roadmap` says so or the files are required (`require_present`, `strict`).
pub(crate) fn evaluate(
    repo: &Path,
    ctx: &GateContext,
    cfg: &RoadmapSection,
    strict: bool,
    require_roadmap: bool,
) -> RoadmapCheckReport {
    let require_present = cfg.require_present || strict;
    let mut violations = Vec::new();
    let mut not_checked = Vec::new();
    let mut advisories = Vec::new();
    let roadmap_rel = normalize_rel_str(&cfg.path);

    let (roadmap_health, milestones) = match contained_text(repo, &cfg.path) {
        Err(msg) => {
            violations.push(RoadmapViolation {
                code: "ROADMAP_INVALID_PATH".to_string(),
                path: roadmap_rel.clone(),
                message: msg,
                kind: ViolationKind::Config,
            });
            (RoadmapHealth::Invalid, 0)
        }
        Ok(None) => {
            if require_present || require_roadmap {
                violations.push(RoadmapViolation {
                    code: "ROADMAP_MISSING".to_string(),
                    path: roadmap_rel.clone(),
                    message: format!("roadmap file `{roadmap_rel}` is missing"),
                    kind: ViolationKind::Missing,
                });
            }
            (RoadmapHealth::Missing, 0)
        }
        Ok(Some(read)) => validate_roadmap_file(
            repo,
            ctx,
            read,
            &roadmap_rel,
            &mut violations,
            &mut not_checked,
            &mut advisories,
        ),
    };

    let status_health = match &cfg.status_path {
        None => StatusHealth::Disabled,
        Some(status_path) => status_check::evaluate_status(
            repo,
            ctx,
            cfg,
            status_path,
            require_present,
            &mut violations,
        ),
    };

    let ok = violations.is_empty();
    RoadmapCheckReport {
        ok,
        roadmap_health,
        status_health,
        milestones,
        violations,
        not_checked,
        advisories,
    }
}

fn validate_roadmap_file(
    repo: &Path,
    ctx: &GateContext,
    read: std::io::Result<String>,
    rel_label: &str,
    violations: &mut Vec<RoadmapViolation>,
    not_checked: &mut Vec<RoadmapUnchecked>,
    advisories: &mut Vec<RoadmapAdvisory>,
) -> (RoadmapHealth, usize) {
    let before = violations.len();
    let raw = match read {
        Ok(s) => s,
        Err(e) => {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                rel_label,
                format!("cannot read roadmap file: {e}"),
            ));
            return (RoadmapHealth::Invalid, 0);
        }
    };
    let doc: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                rel_label,
                format!("roadmap file is not valid JSON: {e}"),
            ));
            return (RoadmapHealth::Invalid, 0);
        }
    };
    let Some(obj) = doc.as_object() else {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            rel_label,
            "roadmap root must be a JSON object",
        ));
        return (RoadmapHealth::Invalid, 0);
    };

    for key in obj.keys() {
        if !matches!(
            key.as_str(),
            "$schema" | "schemaVersion" | "stages" | "milestones"
        ) {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{rel_label}#/{key}"),
                format!("unknown top-level key `{key}` in roadmap document"),
            ));
        }
    }
    if let Some(schema_val) = obj.get("$schema") {
        if !schema_val.is_string() {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{rel_label}#/$schema"),
                "`$schema` must be a string",
            ));
        }
    }
    match obj.get("schemaVersion").and_then(Value::as_u64) {
        Some(2) => {}
        _ => violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            format!("{rel_label}#/schemaVersion"),
            "`schemaVersion` must be integer `2`",
        )),
    }
    let stage_ids = obj.get("stages").map_or_else(BTreeSet::new, |stages| {
        validate_stages(stages, &format!("{rel_label}#/stages"), violations)
    });

    let Some(milestones_arr) = obj.get("milestones").and_then(Value::as_array) else {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            format!("{rel_label}#/milestones"),
            "`milestones` must be a non-empty array",
        ));
        return (RoadmapHealth::Invalid, 0);
    };
    if milestones_arr.is_empty() {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            format!("{rel_label}#/milestones"),
            "`milestones` must contain at least one milestone",
        ));
        return (RoadmapHealth::Invalid, 0);
    }

    let live_subjects: BTreeSet<String> = latest_subjects(ctx)
        .into_iter()
        .map(|s| s.subject_id.as_str().to_string())
        .collect();
    let live_changes = collect_live_changes(repo, ctx);

    let mut seen_ids = BTreeSet::new();
    let mut seen_orders = BTreeSet::new();
    let mut deps_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut named = Named::default();
    let mut designs = Vec::new();

    for (idx, item) in milestones_arr.iter().enumerate() {
        let base_ptr = format!("{rel_label}#/milestones/{idx}");
        let Some(m_obj) = item.as_object() else {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                &base_ptr,
                "milestone entry must be a JSON object",
            ));
            continue;
        };

        if m_obj.contains_key("status") {
            violations.push(schema_violation(
                "ROADMAP_MANUAL_STATUS_FORBIDDEN",
                format!("{base_ptr}/status"),
                format!("manual `status` field is forbidden in {rel_label}; status is derived from links"),
            ));
        }
        for key in m_obj.keys() {
            if !matches!(
                key.as_str(),
                "id" | "title"
                    | "order"
                    | "target"
                    | "owner"
                    | "priority"
                    | "dependsOn"
                    | "links"
                    | "stage"
                    | "lacks"
                    | "design"
                    | "status"
            ) {
                violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{base_ptr}/{key}"),
                    format!("unknown milestone key `{key}`"),
                ));
            }
        }

        let id = match m_obj.get("id").and_then(Value::as_str) {
            Some(s) if is_slug(s) => {
                if !seen_ids.insert(s.to_string()) {
                    violations.push(schema_violation(
                        "ROADMAP_DUPLICATE_ID",
                        format!("{base_ptr}/id"),
                        format!("duplicate milestone id `{s}`"),
                    ));
                }
                Some(s.to_string())
            }
            _ => {
                violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{base_ptr}/id"),
                    "`id` must be a kebab-case slug (`^[a-z0-9][a-z0-9-]*$`)",
                ));
                None
            }
        };

        match m_obj.get("title").and_then(Value::as_str) {
            Some(t) if !t.trim().is_empty() => {}
            _ => violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{base_ptr}/title"),
                "`title` must be a non-empty string",
            )),
        }

        match m_obj.get("order").and_then(Value::as_u64) {
            Some(o) if o >= 1 => {
                if !seen_orders.insert(o) {
                    violations.push(schema_violation(
                        "ROADMAP_DUPLICATE_ORDER",
                        format!("{base_ptr}/order"),
                        format!("duplicate milestone order `{o}`"),
                    ));
                }
            }
            _ => violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{base_ptr}/order"),
                "`order` must be a positive integer (>= 1)",
            )),
        }

        if let Some(target_val) = m_obj.get("target") {
            match target_val.as_str() {
                Some(s) if is_yyyy_mm_dd(s) => {}
                _ => violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{base_ptr}/target"),
                    "`target` must be a valid calendar date in YYYY-MM-DD format",
                )),
            }
        }

        if let Some(owner_val) = m_obj.get("owner") {
            match owner_val.as_str() {
                Some(s) if is_slug(s) => {}
                _ => violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{base_ptr}/owner"),
                    "`owner` must be a kebab-case slug",
                )),
            }
        }

        if let Some(prio_val) = m_obj.get("priority") {
            match prio_val.as_str() {
                Some("P0" | "P1" | "P2") => {}
                _ => violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{base_ptr}/priority"),
                    "`priority` must be one of `P0`, `P1`, or `P2`",
                )),
            }
        }

        if let Some(deps_val) = m_obj.get("dependsOn") {
            let deps = parse_unique_string_array(
                deps_val,
                &format!("{base_ptr}/dependsOn"),
                is_slug,
                "kebab-case milestone slug",
                violations,
            );
            if let Some(mid) = &id {
                deps_map.insert(mid.clone(), deps);
            }
        } else if let Some(mid) = &id {
            deps_map.entry(mid.clone()).or_default();
        }

        if let Some(stage_val) = m_obj.get("stage") {
            match stage_val.as_str() {
                Some(s) if stage_ids.contains(s) => {}
                Some(s) => violations.push(schema_violation(
                    "ROADMAP_UNKNOWN_STAGE",
                    format!("{base_ptr}/stage"),
                    format!("`stage` names unknown stage `{s}`"),
                )),
                None => violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{base_ptr}/stage"),
                    "`stage` must be the id of one of `stages`",
                )),
            }
        }

        if let Some(lacks_val) = m_obj.get("lacks") {
            match lacks_val.as_str() {
                Some(s) if is_non_empty_trimmed(s) && !s.contains(['\n', '\r']) => {}
                _ => violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{base_ptr}/lacks"),
                    "`lacks` must be a non-empty string of one line",
                )),
            }
        }

        if let Some(design_val) = m_obj.get("design") {
            let pointer = format!("{base_ptr}/design");
            let entries = parse_unique_string_array(
                design_val,
                &pointer,
                is_design_ref,
                "Markdown file of the repository (`<path>.md` or `<path>.md#<section>`)",
                violations,
            );
            designs.extend(entries.into_iter().map(|entry| (pointer.clone(), entry)));
        }

        match m_obj.get("links") {
            Some(links_val) => validate_links(
                links_val,
                &format!("{base_ptr}/links"),
                &live_subjects,
                &live_changes,
                &mut named,
                violations,
            ),
            None => violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{base_ptr}/links"),
                "`links` is required",
            )),
        }
    }

    // Validate `dependsOn` references exist and form a DAG.
    for (mid, deps) in &deps_map {
        for dep in deps {
            if !seen_ids.contains(dep) {
                violations.push(schema_violation(
                    "ROADMAP_UNKNOWN_DEPENDENCY",
                    format!("{rel_label}#/milestones/{mid}/dependsOn"),
                    format!("milestone `{mid}` depends on unknown milestone `{dep}`"),
                ));
            }
        }
    }
    detect_dependency_cycles(rel_label, &deps_map, &seen_ids, violations);
    check_named(repo, rel_label, &named, violations, not_checked);
    check_designs(repo, &designs, advisories);

    let health = if violations.len() == before {
        RoadmapHealth::Ok
    } else {
        RoadmapHealth::Invalid
    };
    (health, milestones_arr.len())
}

/// Says of the `design` entries, each with its pointer, those whose document or section is not found. A section is looked
/// for as a brief's design reference is, and a canon server reads the document from the commit. A document is read once.
fn check_designs(repo: &Path, designs: &[(String, String)], advisories: &mut Vec<RoadmapAdvisory>) {
    let mut documents = BTreeMap::new();
    for (pointer, entry) in designs {
        let (file, section) = match entry.split_once('#') {
            Some((file, section)) => (file, Some(section)),
            None => (entry.as_str(), None),
        };
        let anchors = documents
            .entry(file)
            .or_insert_with(|| anchors_in(repo, file));
        let message = match (anchors, section) {
            (Err(why), _) => why.clone(),
            (Ok(anchors), Some(section))
                if !anchors.contains(&crate::brief_refs::percent_decoded(section)) =>
            {
                format!("`{file}` has no section `#{section}`")
            }
            _ => continue,
        };
        advisories.push(RoadmapAdvisory {
            code: "ROADMAP_DESIGN_NOT_FOUND".to_string(),
            path: pointer.clone(),
            message,
        });
    }
}

/// The anchors of the Markdown file `file` of the repository; `Err` says why there is none to look in.
fn anchors_in(repo: &Path, file: &str) -> Result<Vec<String>, String> {
    let text = contained_text(repo, Path::new(file))?
        .ok_or_else(|| format!("`{file}` is not in the repository"))?
        .map_err(|error| format!("`{file}` cannot be read: {error}"))?;
    let anchors = crate::brief_refs::anchors_of(&text);
    Ok(anchors.into_iter().map(|(anchor, _)| anchor).collect())
}

/// The ids of `stages`, for the milestones' `stage` to be looked up in.
fn validate_stages<'a>(
    val: &'a Value,
    ptr: &str,
    violations: &mut Vec<RoadmapViolation>,
) -> BTreeSet<&'a str> {
    let mut ids = BTreeSet::new();
    let Some(stages) = val.as_array() else {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            ptr,
            "`stages` must be an array",
        ));
        return ids;
    };
    for (idx, stage) in stages.iter().enumerate() {
        let ptr = format!("{ptr}/{idx}");
        let Some(obj) = stage.as_object() else {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                ptr,
                "stage entry must be a JSON object",
            ));
            continue;
        };
        for key in obj.keys() {
            if !matches!(key.as_str(), "id" | "title" | "held") {
                violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{ptr}/{key}"),
                    format!("unknown stage key `{key}`"),
                ));
            }
        }
        match obj.get("id").and_then(Value::as_str) {
            Some(id) if is_slug(id) => {
                if !ids.insert(id) {
                    violations.push(schema_violation(
                        "ROADMAP_DUPLICATE_ID",
                        format!("{ptr}/id"),
                        format!("duplicate stage id `{id}`"),
                    ));
                }
            }
            _ => violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{ptr}/id"),
                "`id` must be a kebab-case slug (`^[a-z0-9][a-z0-9-]*$`)",
            )),
        }
        if !obj
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(is_non_empty_trimmed)
        {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{ptr}/title"),
                "`title` must be a non-empty string",
            ));
        }
        let Some(held_val) = obj.get("held") else {
            continue;
        };
        let Some(held) = held_val.as_object() else {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{ptr}/held"),
                "`held` must be an object with `basis`",
            ));
            continue;
        };
        for key in held.keys() {
            if key != "basis" {
                violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{ptr}/held/{key}"),
                    format!("unknown key `{key}` in `held`"),
                ));
            }
        }
        if !held
            .get("basis")
            .and_then(Value::as_str)
            .is_some_and(is_non_empty_trimmed)
        {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{ptr}/held/basis"),
                "`held.basis` must be a non-empty string",
            ));
        }
    }
    ids
}

/// The ids of `links.items` and `links.works` of all milestones, to be looked up once.
#[derive(Default)]
struct Named {
    items: Vec<milestones::Mention>,
    works: Vec<milestones::Mention>,
}

/// Says of the named items and works those that are none, and those that were not looked up.
fn check_named(
    repo: &Path,
    rel_label: &str,
    named: &Named,
    violations: &mut Vec<RoadmapViolation>,
    not_checked: &mut Vec<RoadmapUnchecked>,
) {
    if named.items.is_empty() && named.works.is_empty() {
        return;
    }
    match milestones::missing(repo, &named.items, &named.works) {
        Ok((missing, unchecked)) => {
            violations.extend(
                missing
                    .into_iter()
                    .map(|held| schema_violation(held.code, held.pointer, held.message)),
            );
            not_checked.extend(unchecked);
        }
        Err(error) => violations.push(schema_violation(
            "ROADMAP_LINKS_UNREAD",
            rel_label,
            format!(
                "`links.items` and `links.works` could not be looked up: {}",
                error.message()
            ),
        )),
    }
}

/// Whether `text` names an item: `<source>#<item>`, or with `<owner/name>:` before it one of another repository.
fn is_item_ref(text: &str) -> bool {
    !text.contains("://")
        && crate::works::items::parse_item_id(&ItemRef::parse(text, "").item).is_ok()
}

fn is_work_name(text: &str) -> bool {
    !text.is_empty() && !text.contains(|c: char| c.is_whitespace() || c.is_control())
}

fn validate_links(
    val: &Value,
    ptr: &str,
    live_subjects: &BTreeSet<String>,
    live_changes: &BTreeSet<String>,
    named: &mut Named,
    violations: &mut Vec<RoadmapViolation>,
) {
    let Some(obj) = val.as_object() else {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            ptr,
            "`links` must be a non-empty JSON object",
        ));
        return;
    };
    if obj.is_empty() {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            ptr,
            "`links` must contain at least one link entry",
        ));
        return;
    }
    for key in obj.keys() {
        if !matches!(
            key.as_str(),
            "canon"
                | "changes"
                | "specs"
                | "until"
                | "statements"
                | "release"
                | "directives"
                | "chains"
                | "items"
                | "works"
        ) {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{ptr}/{key}"),
                format!("unknown link key `{key}`"),
            ));
        }
    }

    if let Some(canon_val) = obj.get("canon") {
        let subjects = parse_unique_string_array(
            canon_val,
            &format!("{ptr}/canon"),
            is_slug,
            "kebab-case subject slug",
            violations,
        );
        for subj in subjects {
            if !live_subjects.contains(&subj) {
                violations.push(schema_violation(
                    "ROADMAP_UNKNOWN_SUBJECT",
                    format!("{ptr}/canon"),
                    format!("linked canon subject `{subj}` does not exist in the canon ledger"),
                ));
            }
        }
    }

    if let Some(changes_val) = obj.get("changes") {
        let changes = parse_unique_string_array(
            changes_val,
            &format!("{ptr}/changes"),
            is_slug,
            "kebab-case change slug",
            violations,
        );
        for ch in changes {
            if !live_changes.contains(&ch) {
                violations.push(schema_violation(
                    "ROADMAP_UNKNOWN_CHANGE",
                    format!("{ptr}/changes"),
                    format!("linked canon change `{ch}` does not exist in `.canon/changes/` or the canon ledger"),
                ));
            }
        }
    }

    let has_specs = obj.contains_key("specs");
    let has_until = obj.contains_key("until");
    if has_until && !has_specs {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            format!("{ptr}/until"),
            "`links.until` is only valid alongside `links.specs`",
        ));
    }
    if let Some(until_val) = obj.get("until") {
        match until_val.as_str() {
            Some("draft" | "candidate" | "stable") => {}
            _ => violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{ptr}/until"),
                "`links.until` must be one of `draft`, `candidate`, or `stable`",
            )),
        }
    }
    if let Some(specs_val) = obj.get("specs") {
        if specs_val.as_str() == Some("all") {
            if !has_until {
                violations.push(schema_violation(
                    "ROADMAP_INVALID_SCHEMA",
                    format!("{ptr}/until"),
                    "`links.until` is required when `links.specs` is `\"all\"`",
                ));
            }
        } else {
            let _ = parse_unique_string_array(
                specs_val,
                &format!("{ptr}/specs"),
                is_spec_id,
                "spec id (`^[A-Z]+-[0-9]{4}$`)",
                violations,
            );
        }
    }

    if let Some(stmts_val) = obj.get("statements") {
        let _ = parse_unique_string_array(
            stmts_val,
            &format!("{ptr}/statements"),
            is_statement_id,
            "statement id",
            violations,
        );
    }

    if let Some(rel_val) = obj.get("release") {
        validate_release_link(rel_val, &format!("{ptr}/release"), violations);
    }

    if let Some(dir_val) = obj.get("directives") {
        let _ = parse_unique_string_array(
            dir_val,
            &format!("{ptr}/directives"),
            is_non_empty_trimmed,
            "non-empty identifier string",
            violations,
        );
    }

    if let Some(chains_val) = obj.get("chains") {
        let _ = parse_unique_string_array(
            chains_val,
            &format!("{ptr}/chains"),
            is_non_empty_trimmed,
            "non-empty identifier string",
            violations,
        );
    }

    if let Some(items_val) = obj.get("items") {
        let pointer = format!("{ptr}/items");
        let items = parse_unique_string_array(
            items_val,
            &pointer,
            is_item_ref,
            "item id (`<source>#<item>`)",
            violations,
        );
        named
            .items
            .extend(items.into_iter().map(|name| milestones::Mention {
                pointer: pointer.clone(),
                name,
            }));
    }

    if let Some(works_val) = obj.get("works") {
        let pointer = format!("{ptr}/works");
        let works =
            parse_unique_string_array(works_val, &pointer, is_work_name, "work id", violations);
        named
            .works
            .extend(works.into_iter().map(|name| milestones::Mention {
                pointer: pointer.clone(),
                name,
            }));
    }
}

fn validate_release_link(val: &Value, ptr: &str, violations: &mut Vec<RoadmapViolation>) {
    let Some(obj) = val.as_object() else {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            ptr,
            "`links.release` must be an object with `tagPrefix` and `version`",
        ));
        return;
    };
    for key in obj.keys() {
        if !matches!(key.as_str(), "tagPrefix" | "version") {
            violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{ptr}/{key}"),
                format!("unknown key `{key}` in `links.release`"),
            ));
        }
    }
    if !obj.get("tagPrefix").is_some_and(Value::is_string) {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            format!("{ptr}/tagPrefix"),
            "`links.release.tagPrefix` must be a string",
        ));
    }
    match obj.get("version").and_then(Value::as_str) {
        Some(v) if is_semver(v) => {}
        _ => violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            format!("{ptr}/version"),
            "`links.release.version` must be a semantic version string",
        )),
    }
}

fn detect_dependency_cycles(
    rel_label: &str,
    deps_map: &BTreeMap<String, Vec<String>>,
    known: &BTreeSet<String>,
    violations: &mut Vec<RoadmapViolation>,
) {
    struct DfsState<'a> {
        deps_map: &'a BTreeMap<String, Vec<String>>,
        known: &'a BTreeSet<String>,
        color: BTreeMap<&'a str, u8>,
        stack: Vec<&'a str>,
        reported: BTreeSet<String>,
        rel_label: &'a str,
    }

    fn dfs<'a>(node: &'a str, st: &mut DfsState<'a>, violations: &mut Vec<RoadmapViolation>) {
        st.color.insert(node, 1);
        st.stack.push(node);
        if let Some(deps) = st.deps_map.get(node) {
            for dep in deps {
                if !st.known.contains(dep) {
                    continue;
                }
                let dep_str = dep.as_str();
                match st.color.get(dep_str).copied().unwrap_or(0) {
                    0 => dfs(dep_str, st, violations),
                    1 => {
                        if let Some(pos) = st.stack.iter().position(|&n| n == dep_str) {
                            let mut cycle: Vec<&str> = st.stack[pos..].to_vec();
                            cycle.push(dep_str);
                            let path_str = cycle.join(" -> ");
                            if st.reported.insert(path_str.clone()) {
                                violations.push(schema_violation(
                                    "ROADMAP_DEPENDENCY_CYCLE",
                                    format!("{}#/milestones/{node}/dependsOn", st.rel_label),
                                    format!("milestone dependency cycle detected: {path_str}"),
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let _ = st.stack.pop();
        st.color.insert(node, 2);
    }

    let mut st = DfsState {
        deps_map,
        known,
        color: BTreeMap::new(),
        stack: Vec::new(),
        reported: BTreeSet::new(),
        rel_label,
    };

    for node in deps_map.keys() {
        if st.color.get(node.as_str()).copied().unwrap_or(0) == 0 {
            dfs(node.as_str(), &mut st, violations);
        }
    }
}

fn collect_live_changes(repo: &Path, ctx: &GateContext) -> BTreeSet<String> {
    let mut changes = BTreeSet::new();
    for ch in &ctx.changes {
        changes.insert(ch.change_id.as_str().to_string());
    }
    for s in latest_subjects(ctx) {
        for cid in canon_gate::spec_coverage::subject_change_ids(ctx, s) {
            changes.insert(cid.as_str().to_string());
        }
    }
    let changes_dir = repo.join(".canon").join("changes");
    if let Ok(entries) = std::fs::read_dir(&changes_dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    if !name.starts_with('.') {
                        changes.insert(name.to_string());
                    }
                }
            }
        }
    }
    changes
}

fn parse_unique_string_array<F>(
    val: &Value,
    ptr: &str,
    valid: F,
    expected: &str,
    violations: &mut Vec<RoadmapViolation>,
) -> Vec<String>
where
    F: Fn(&str) -> bool,
{
    let Some(arr) = val.as_array() else {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            ptr,
            format!("must be a non-empty array of {expected}"),
        ));
        return Vec::new();
    };
    if arr.is_empty() {
        violations.push(schema_violation(
            "ROADMAP_INVALID_SCHEMA",
            ptr,
            format!("array must not be empty (expected {expected})"),
        ));
        return Vec::new();
    }
    let mut out = Vec::with_capacity(arr.len());
    let mut seen = BTreeSet::new();
    for (i, item) in arr.iter().enumerate() {
        match item.as_str() {
            Some(s) if valid(s) => {
                if seen.insert(s.to_string()) {
                    out.push(s.to_string());
                } else {
                    violations.push(schema_violation(
                        "ROADMAP_INVALID_SCHEMA",
                        format!("{ptr}/{i}"),
                        format!("duplicate entry `{s}`"),
                    ));
                }
            }
            _ => violations.push(schema_violation(
                "ROADMAP_INVALID_SCHEMA",
                format!("{ptr}/{i}"),
                format!("invalid entry (expected {expected})"),
            )),
        }
    }
    out
}

pub(crate) fn schema_violation(
    code: &str,
    path: impl Into<String>,
    message: impl Into<String>,
) -> RoadmapViolation {
    RoadmapViolation {
        code: code.to_string(),
        path: path.into(),
        message: message.into(),
        kind: ViolationKind::Schema,
    }
}

pub(crate) fn is_slug(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn is_non_empty_trimmed(s: &str) -> bool {
    !s.trim().is_empty()
}

fn is_yyyy_mm_dd(s: &str) -> bool {
    s.len() == 10 && NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

fn is_spec_id(s: &str) -> bool {
    let Some((prefix, num)) = s.split_once('-') else {
        return false;
    };
    !prefix.is_empty()
        && prefix.bytes().all(|b| b.is_ascii_uppercase())
        && num.len() == 4
        && num.bytes().all(|b| b.is_ascii_digit())
}

fn is_statement_id(s: &str) -> bool {
    let body = s
        .strip_suffix("-*")
        .or_else(|| s.strip_suffix('*'))
        .unwrap_or(s);
    if body.is_empty() {
        return false;
    }
    let bytes = body.as_bytes();
    if !bytes[0].is_ascii_uppercase() {
        return false;
    }
    body.split('-')
        .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn is_semver(s: &str) -> bool {
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3
        || !parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    if let Some(p) = pre {
        if p.is_empty()
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        {
            return false;
        }
    }
    true
}
