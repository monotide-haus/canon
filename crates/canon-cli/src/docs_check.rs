//! `canon docs check`: lint one or more design documents against `design-doc/*` rules.

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::design_doc::{check_design_doc, DesignDocLevel, DesignDocOptions, DesignDocReport};
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli::docs::DocsCheckArgs;
use crate::cli_error::{refused, CliError, CliErrorExt as _};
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
    pub by_rule: BTreeMap<String, usize>,
    pub files: Vec<DesignDocReport>,
}

impl Report for DocsCheckReport {}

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

fn build(args: &DocsCheckArgs) -> Result<DocsCheckReport, CliError> {
    if args.paths.is_empty() {
        return Err(refused(
            "INPUT_INVALID",
            "at least one design document path is required",
        )
        .hint(atip::Hint::text(
            "pass one or more markdown files: `canon docs check docs/01-design.md`",
        )));
    }

    let supersedes = match &args.supersedes {
        Some(path) => load_supersedes(path)?,
        None => BTreeMap::new(),
    };
    let options = DesignDocOptions {
        section_only: args.section_only,
        supersedes,
    };

    let mut files = Vec::with_capacity(args.paths.len());
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut infos = 0usize;
    let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();

    for path in &args.paths {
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
        let report = check_design_doc(&display, &text, &options);
        errors += report.summary.errors;
        warnings += report.summary.warnings;
        infos += report.summary.infos;
        for (rule, count) in &report.summary.by_rule {
            *by_rule.entry(rule.clone()).or_insert(0) += *count;
        }
        files.push(report);
    }

    Ok(DocsCheckReport {
        clean: errors == 0,
        files_checked: files.len(),
        errors,
        warnings,
        infos,
        by_rule,
        files,
    })
}

fn print_human(report: &DocsCheckReport) {
    println!(
        "docs check: {} file(s), {} error(s), {} warning(s), {} info(s)",
        report.files_checked, report.errors, report.warnings, report.infos
    );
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
