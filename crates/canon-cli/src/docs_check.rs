//! `canon docs check`: lint one or more design documents against `design-doc/*` rules.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use canon_gate::design_doc::{
    DesignDocFinding, DesignDocLevel, DesignDocOptions, DesignDocReport, check_design_doc,
};
use canon_store::git::GitCall;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli::docs::DocsCheckArgs;
use crate::cli_error::{CliError, CliErrorExt as _, refused};
use crate::reports::Report;

/// Aggregate report emitted by `canon docs check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocsCheckReport {
    pub clean: bool,
    pub files_checked: usize,
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grandfathered_violations: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_since_expired: Option<bool>,
    pub by_rule: BTreeMap<String, usize>,
    pub files: Vec<DesignDocReport>,
}

impl Report for DocsCheckReport {}

struct ChangedSinceWindow {
    rev: String,
    until: DateTime<Utc>,
    approval: String,
    expired: bool,
}

fn load_supersedes(path: &Path) -> Result<BTreeMap<String, String>, CliError> {
    let raw = std::fs::read_to_string(path).map_err(|e| {
        let code = if e.kind() == std::io::ErrorKind::NotFound {
            "FILE_NOT_FOUND"
        } else {
            "FILE_INVALID"
        };
        refused(
            code,
            format!("cannot read supersedes file `{}`: {e}", path.display()),
        )
        .hint(atip::Hint::text(
            "pass a readable JSON object mapping old ground IDs to replacement ground IDs",
        ))
    })?;
    serde_json::from_str::<BTreeMap<String, String>>(&raw).map_err(|e| {
        refused(
            "FILE_INVALID",
            format!("invalid JSON in supersedes file `{}`: {e}", path.display()),
        )
        .hint(atip::Hint::text(
            "provide a JSON object such as {\"old_id\": \"new_id\"}",
        ))
    })
}

fn parse_changed_since(
    args: &DocsCheckArgs,
    now: DateTime<Utc>,
) -> Result<Option<ChangedSinceWindow>, CliError> {
    let rev = args.changed_since.as_deref().map(str::trim);
    let until_raw = args.until.as_deref().map(str::trim);
    let approval_raw = args.approval_ref.as_deref().map(str::trim);

    match (rev, until_raw, approval_raw) {
        (None, None, None) => Ok(None),
        (None, Some(_), _) => Err(refused(
            "INPUT_INVALID",
            "`--until` requires `--changed-since <rev>` and `--approval-ref <ref>`",
        )
        .field("/changedSince")
        .hint(atip::Hint::text(
            "pass `--changed-since <rev> --until <RFC3339> --approval-ref <ref>` together",
        ))),
        (None, None, Some(_)) => Err(refused(
            "INPUT_INVALID",
            "`--approval-ref` requires `--changed-since <rev>` and `--until <RFC3339>`",
        )
        .field("/changedSince")
        .hint(atip::Hint::text(
            "pass `--changed-since <rev> --until <RFC3339> --approval-ref <ref>` together",
        ))),
        (Some(""), _, _) => Err(refused(
            "INPUT_INVALID",
            "`--changed-since` must not be empty",
        )
        .field("/changedSince")),
        (Some(_), None, _) => Err(refused(
            "INPUT_INVALID",
            "`--changed-since` requires `--until <RFC3339>` so legacy grandfathering expires automatically",
        )
        .field("/until")
        .hint(atip::Hint::text(
            "add `--until <RFC3339> --approval-ref <ref>` alongside `--changed-since`",
        ))),
        (Some(_), Some(_), None) => Err(refused(
            "INPUT_INVALID",
            "`--changed-since` requires `--approval-ref <ref>` naming the approval that granted the migration window",
        )
        .field("/approvalRef")
        .hint(atip::Hint::text(
            "add `--approval-ref <ref>` alongside `--changed-since` and `--until`",
        ))),
        (Some(rev), Some(until_text), Some(approval)) => {
            if approval.is_empty() {
                return Err(refused(
                    "INPUT_INVALID",
                    "`--approval-ref` must not be empty",
                )
                .field("/approvalRef"));
            }
            let until = DateTime::parse_from_rfc3339(until_text)
                .map(|dt| dt.with_timezone(&Utc))
                .or_else(|e| {
                    chrono::NaiveDate::parse_from_str(until_text, "%Y-%m-%d")
                        .ok()
                        .and_then(|d| d.and_hms_opt(0, 0, 0))
                        .map(|dt| dt.and_utc())
                        .ok_or(e)
                })
                .map_err(|e| {
                    refused(
                        "INPUT_INVALID",
                        format!("invalid `--until` timestamp `{until_text}`: {e}"),
                    )
                    .reason("VALIDATOR")
                    .field("/until")
                    .hint(atip::Hint::text(
                        "pass an RFC 3339 timestamp with offset, such as `2027-01-02T18:00:00+09:00`",
                    ))
                })?;
            Ok(Some(ChangedSinceWindow {
                rev: rev.to_string(),
                until,
                approval: approval.to_string(),
                expired: now > until,
            }))
        }
    }
}

fn is_generated_doc(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.ends_with(".gen.md"))
}

fn select_paths(paths: &[PathBuf]) -> Vec<&PathBuf> {
    let any_non_gen = paths.iter().any(|p| !is_generated_doc(p));
    if any_non_gen {
        paths.iter().filter(|p| !is_generated_doc(p)).collect()
    } else {
        paths.iter().collect()
    }
}

fn resolve_git_root(first_path: &Path) -> Result<PathBuf, CliError> {
    let probe = first_path
        .canonicalize()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .or_else(|| first_path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let probe = if probe.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        probe
    };
    let out = GitCall::new(&probe)
        .args(["rev-parse", "--show-toplevel"])
        .run()
        .map_err(|e| {
            refused(
                "INPUT_INVALID",
                format!("`--changed-since` requires a git repository: {e}"),
            )
            .field("/changedSince")
        })?;
    Ok(PathBuf::from(out.stdout_trimmed()))
}

fn verify_git_rev(git_root: &Path, rev: &str) -> Result<(), CliError> {
    let commit = format!("{rev}^{{commit}}");
    GitCall::new(git_root)
        .args(["rev-parse", "--verify", "--end-of-options", &commit])
        .run()
        .map_err(|_git_err| {
            refused(
                "INPUT_INVALID",
                format!("unknown git revision `{rev}` for `--changed-since`"),
            )
            .field("/changedSince")
            .hint(atip::Hint::text(
                "fetch or pass an existing commit/ref such as `origin/main` or `HEAD~1`",
            ))
        })?;
    Ok(())
}

fn read_base_text(git_root: &Path, rev: &str, path: &Path) -> Option<String> {
    let abs_root = git_root.canonicalize().ok()?;
    let abs_path = path.canonicalize().ok()?;
    let rel = abs_path.strip_prefix(&abs_root).ok()?;
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    let spec = format!("{rev}:{rel_str}");
    let out = GitCall::new(git_root).args(["show", &spec]).run().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Extract markdown section key matching `canon_gate::design_doc::Section`:
/// `{#anchor}` stripped of `#`, else trimmed heading title.
fn parse_heading_key(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = trimmed[hashes..].strip_prefix(' ')?.trim();
    if rest.is_empty() {
        return None;
    }
    if let Some(open) = rest.rfind("{#")
        && let Some(close) = rest[open + 2..].find('}')
    {
        let anchor = rest[open + 2..open + 2 + close].trim();
        if !anchor.is_empty() {
            return Some(anchor.to_string());
        }
    }
    Some(rest.to_string())
}

/// Partition a markdown document into `None` (frontmatter/preamble) and `Some(section_key)` bodies.
fn split_sections(text: &str) -> BTreeMap<Option<String>, String> {
    let mut map: BTreeMap<Option<String>, String> = BTreeMap::new();
    let mut current: Option<String> = None;
    let mut in_fence = false;

    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        } else if !in_fence && let Some(key) = parse_heading_key(line) {
            current = Some(key);
        }
        let entry = map.entry(current.clone()).or_default();
        entry.push_str(line.trim_end());
        entry.push('\n');
    }
    for value in map.values_mut() {
        let trimmed = value.trim_end().to_string();
        *value = trimmed;
    }
    map
}

fn finding_grandfather_key(f: &DesignDocFinding) -> (String, Option<String>, Option<String>) {
    (f.rule.clone(), f.section.clone(), f.matched.clone())
}

/// Filter out errors in unchanged sections that were already present at `rev`.
/// Returns the number of grandfathered errors removed from `report`.
fn apply_changed_since(
    display: &str,
    cur_text: &str,
    base_text: &str,
    options: &DesignDocOptions,
    report: &mut DesignDocReport,
) -> usize {
    let base_report = check_design_doc(display, base_text, options);
    let base_sections = split_sections(base_text);
    let cur_sections = split_sections(cur_text);

    let mut base_error_counts: BTreeMap<(String, Option<String>, Option<String>), usize> =
        BTreeMap::new();
    for f in &base_report.findings {
        if f.level == DesignDocLevel::Error {
            *base_error_counts
                .entry(finding_grandfather_key(f))
                .or_insert(0) += 1;
        }
    }

    let mut grandfathered = 0usize;
    let mut kept = Vec::with_capacity(report.findings.len());
    for f in std::mem::take(&mut report.findings) {
        if f.level == DesignDocLevel::Error {
            let section_unchanged = match &f.section {
                Some(sec) => {
                    base_sections.get(&Some(sec.clone())) == cur_sections.get(&Some(sec.clone()))
                }
                None => base_sections.get(&None) == cur_sections.get(&None),
            };
            let key = finding_grandfather_key(&f);
            if section_unchanged
                && let Some(remaining) = base_error_counts.get_mut(&key)
                && *remaining > 0
            {
                *remaining -= 1;
                grandfathered += 1;
                continue;
            }
        }
        kept.push(f);
    }

    if grandfathered > 0 {
        let mut errors = 0usize;
        let mut warnings = 0usize;
        let mut infos = 0usize;
        let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();
        for f in &kept {
            match f.level {
                DesignDocLevel::Error => errors += 1,
                DesignDocLevel::Warn => warnings += 1,
                DesignDocLevel::Info => infos += 1,
            }
            *by_rule.entry(f.rule.clone()).or_insert(0) += 1;
        }
        report.summary.errors = errors;
        report.summary.warnings = warnings;
        report.summary.infos = infos;
        report.summary.by_rule = by_rule;
    }
    report.findings = kept;
    grandfathered
}

fn build(args: &DocsCheckArgs) -> Result<DocsCheckReport, CliError> {
    build_at(args, Utc::now())
}

fn build_at(args: &DocsCheckArgs, now: DateTime<Utc>) -> Result<DocsCheckReport, CliError> {
    if args.paths.is_empty() {
        return Err(refused(
            "INPUT_INVALID",
            "at least one design document path is required",
        )
        .hint(atip::Hint::text(
            "pass one or more markdown files: `canon docs check docs/01-design.md`",
        )));
    }

    let window = parse_changed_since(args, now)?;
    let supersedes = match &args.supersedes {
        Some(path) => load_supersedes(path)?,
        None => BTreeMap::new(),
    };
    let options = DesignDocOptions {
        section_only: args.section_only,
        supersedes,
    };

    let selected = select_paths(&args.paths);
    let git_root = match &window {
        Some(w) if !w.expired => {
            let root = resolve_git_root(selected[0])?;
            verify_git_rev(&root, &w.rev)?;
            Some(root)
        }
        _ => None,
    };

    let mut files = Vec::with_capacity(selected.len());
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut infos = 0usize;
    let mut grandfathered_total = 0usize;
    let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();

    for path in selected {
        let text = std::fs::read_to_string(path).map_err(|e| {
            let code = if e.kind() == std::io::ErrorKind::NotFound {
                "FILE_NOT_FOUND"
            } else {
                "FILE_INVALID"
            };
            refused(
                code,
                format!("cannot read design document `{}`: {e}", path.display()),
            )
            .hint(atip::Hint::text(
                "check that the file path exists and is readable UTF-8",
            ))
        })?;
        let display = path.display().to_string();
        let mut report = check_design_doc(&display, &text, &options);
        if let (Some(w), Some(root)) = (&window, &git_root)
            && !w.expired
            && let Some(base_text) = read_base_text(root, &w.rev, path)
        {
            grandfathered_total +=
                apply_changed_since(&display, &text, &base_text, &options, &mut report);
        }
        errors += report.summary.errors;
        warnings += report.summary.warnings;
        infos += report.summary.infos;
        for (rule, count) in &report.summary.by_rule {
            *by_rule.entry(rule.clone()).or_insert(0) += *count;
        }
        files.push(report);
    }

    let (grandfathered_violations, until, approval, changed_since_expired) = match window {
        Some(w) => (
            Some(grandfathered_total),
            Some(w.until),
            Some(w.approval),
            w.expired.then_some(true),
        ),
        None => (None, None, None, None),
    };

    Ok(DocsCheckReport {
        clean: errors == 0,
        files_checked: files.len(),
        errors,
        warnings,
        infos,
        grandfathered_violations,
        until,
        approval,
        changed_since_expired,
        by_rule,
        files,
    })
}

fn print_human(report: &DocsCheckReport) {
    println!(
        "docs check: {} file(s), {} error(s), {} warning(s), {} info(s)",
        report.files_checked, report.errors, report.warnings, report.infos
    );
    if let (Some(gf), Some(until), Some(approval)) = (
        report.grandfathered_violations,
        &report.until,
        &report.approval,
    ) {
        if report.changed_since_expired == Some(true) {
            println!(
                "  changed-since window expired at {} (approval: {}); all sections enforced",
                until.to_rfc3339(),
                approval
            );
        } else {
            println!(
                "  grandfathered: {gf} legacy error(s) (until {}, approval: {})",
                until.to_rfc3339(),
                approval
            );
        }
    }
    for file in &report.files {
        println!(
            "  {} — sections: {}, decisions: {} (ungrounded: {}), errors: {}, warnings: {}, infos: {}",
            file.path,
            file.summary.feature_sections,
            file.summary.parsed_decisions,
            file.summary.ungrounded_decisions,
            file.summary.errors,
            file.summary.warnings,
            file.summary.infos,
        );
        for f in &file.findings {
            let tag = match f.level {
                DesignDocLevel::Error => "error",
                DesignDocLevel::Warn => "warn",
                DesignDocLevel::Info => "info",
            };
            let sec = f.section.as_deref().unwrap_or("-");
            println!(
                "    [{tag}] {} (line {}, section {}): {}",
                f.rule, f.line, sec, f.message
            );
        }
    }
}

/// CLI entrypoint for `canon docs check`.
pub(crate) fn run(args: &DocsCheckArgs) -> u8 {
    match build(args) {
        Ok(report) => {
            if !report.clean {
                if args.json {
                    let error = crate::cli_error::failed(
                        "DOCS_CHECK_FAILED",
                        format!(
                            "{} error(s) in {} design document(s)",
                            report.errors, report.files_checked
                        ),
                    )
                    .reason("ERRORS")
                    .hint(atip::Hint::text(
                        "fix each error in `data.files`, then run `canon docs check` again",
                    ));
                    return error.emit_with_data("canon docs check", true, &report);
                }
                print_human(&report);
                return 1;
            }
            if args.json {
                crate::json_out::data("docs check", &report);
                return 0;
            }
            print_human(&report);
            0
        }
        Err(e) => e.emit("canon docs check", args.json),
    }
}
