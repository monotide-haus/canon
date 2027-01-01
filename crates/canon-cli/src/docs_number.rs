//! `canon docs number`: assign `TBR-NN` tracking IDs to untracked `[가정]` / `[미결]` markers
//! and append matching rows to each document's `{#open-questions}` table.

use std::path::{Path, PathBuf};

use canon_gate::design_doc_number::{
    MissingQuestion, NumberDocError, NumberDocOptions, NumberDocSummary, QuestionEntry,
    QuestionKind, number_design_doc,
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli::docs::DocsNumberArgs;
use crate::cli_error::{CliError, CliErrorExt as _, failed, refused};
use crate::reports::Report;

/// Aggregate report emitted by `canon docs number`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocsNumberReport {
    /// True when `--dry-run` previewed the numbering without modifying any files.
    pub dry_run: bool,
    /// True when no document required any change (already numbered or no untracked markers).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unchanged: bool,
    pub files_processed: usize,
    pub files_changed: usize,
    pub assumptions_numbered: usize,
    pub assumption_ids_created: usize,
    pub open_questions_numbered: usize,
    pub open_question_ids_created: usize,
    pub table_rows_added: usize,
    pub skipped_legend: usize,
    pub skipped_answered: usize,
    pub files: Vec<NumberDocSummary>,
}

impl Report for DocsNumberReport {}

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

fn parse_map_key(key: &str) -> (Option<String>, Option<usize>, Option<String>) {
    let trimmed = key.trim();
    if let Ok(line) = trimmed.parse::<usize>() {
        return (None, Some(line), None);
    }
    if let Some((left, right)) = trimmed.rsplit_once(':')
        && let Ok(line) = right.trim().parse::<usize>()
        && !left.trim().is_empty()
    {
        return (Some(left.trim().to_string()), Some(line), None);
    }
    (
        None,
        None,
        Some(trimmed.trim_start_matches('#').to_string()),
    )
}

fn load_questions(path: &Path) -> Result<Vec<QuestionEntry>, CliError> {
    let raw = std::fs::read_to_string(path).map_err(|e| {
        let code = if e.kind() == std::io::ErrorKind::NotFound {
            "FILE_NOT_FOUND"
        } else {
            "FILE_INVALID"
        };
        refused(
            code,
            format!("cannot read questions file `{}`: {e}", path.display()),
        )
        .hint(atip::Hint::text(
            "pass a readable JSON array of `{file, line, question, ...}` entries or a key-to-question JSON object",
        ))
    })?;
    let val: serde_json::Value = serde_json::from_str(&raw).map_err(|e| {
        refused(
            "FILE_INVALID",
            format!("invalid JSON in questions file `{}`: {e}", path.display()),
        )
        .hint(atip::Hint::text(
            "provide a valid JSON array of question objects or a JSON object mapping `<file>:<line>` / `<line>` / `<anchor>` to question text",
        ))
    })?;

    match val {
        serde_json::Value::Array(_) => {
            serde_json::from_value::<Vec<QuestionEntry>>(val).map_err(|e| {
                refused(
                    "FILE_INVALID",
                    format!(
                        "invalid question entry in `{}`: {e}",
                        path.display()
                    ),
                )
                .hint(atip::Hint::text(
                    "each entry must be an object with fields such as `file`, `line`, `kind`, `question`, `reason`, `group`, `owner`, `due`",
                ))
            })
        }
        serde_json::Value::Object(map) => {
            let mut entries = Vec::with_capacity(map.len());
            for (k, v) in map {
                let (file, line, anchor) = parse_map_key(&k);
                match v {
                    serde_json::Value::String(q) => entries.push(QuestionEntry {
                        file,
                        line,
                        anchor,
                        kind: QuestionKind::Open,
                        question: Some(q),
                        ..Default::default()
                    }),
                    serde_json::Value::Object(_) => {
                        let mut entry: QuestionEntry =
                            serde_json::from_value(v).map_err(|e| {
                                refused(
                                    "FILE_INVALID",
                                    format!(
                                        "invalid question object for key `{k}` in `{}`: {e}",
                                        path.display()
                                    ),
                                )
                            })?;
                        if entry.file.is_none() {
                            entry.file = file;
                        }
                        if entry.line.is_none() {
                            entry.line = line;
                        }
                        if entry.anchor.is_none() {
                            entry.anchor = anchor;
                        }
                        entries.push(entry);
                    }
                    _ => {
                        return Err(refused(
                            "FILE_INVALID",
                            format!(
                                "value for key `{k}` in `{}` must be a string or question object",
                                path.display()
                            ),
                        ));
                    }
                }
            }
            Ok(entries)
        }
        _ => Err(refused(
            "FILE_INVALID",
            format!(
                "questions file `{}` must contain a JSON array or object",
                path.display()
            ),
        )),
    }
}

fn format_missing_questions(missing: &[MissingQuestion]) -> String {
    let preview: Vec<String> = missing
        .iter()
        .take(10)
        .map(|m| {
            let sec = m.section.as_deref().unwrap_or("-");
            format!("{}:{} ({sec})", m.path, m.line)
        })
        .collect();
    if missing.len() > 10 {
        format!(
            "{} untracked `[미결]` marker(s) have no question text: {}, ... (+{} more)",
            missing.len(),
            preview.join(", "),
            missing.len() - 10
        )
    } else {
        format!(
            "{} untracked `[미결]` marker(s) have no question text: {}",
            missing.len(),
            preview.join(", ")
        )
    }
}

fn build(args: &DocsNumberArgs) -> Result<DocsNumberReport, CliError> {
    if args.paths.is_empty() {
        return Err(refused(
            "INPUT_INVALID",
            "at least one design document path is required",
        )
        .hint(atip::Hint::text(
            "pass one or more markdown files: `canon docs number docs/01-design.md --owner team --due 2027-01-15`",
        )));
    }

    let questions = match &args.questions {
        Some(path) => load_questions(path)?,
        None => Vec::new(),
    };
    let options = NumberDocOptions {
        owner: args.owner.as_deref(),
        due: args.due.as_deref(),
        questions: &questions,
    };

    let selected = select_paths(&args.paths);
    let mut planned: Vec<(&PathBuf, String, NumberDocSummary)> = Vec::with_capacity(selected.len());
    let mut all_missing: Vec<MissingQuestion> = Vec::new();
    let mut first_missing_owner: Option<String> = None;
    let mut first_missing_due: Option<String> = None;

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
        match number_design_doc(&display, &text, &options) {
            Ok(out) => planned.push((path, out.text, out.summary)),
            Err(NumberDocError::MissingQuestions(items)) => all_missing.extend(items),
            Err(NumberDocError::MissingOwner { path: p }) => {
                if first_missing_owner.is_none() {
                    first_missing_owner = Some(p);
                }
            }
            Err(NumberDocError::MissingDue { path: p }) => {
                if first_missing_due.is_none() {
                    first_missing_due = Some(p);
                }
            }
        }
    }

    // Refuse atomically before writing any file if any document had missing inputs.
    if !all_missing.is_empty() {
        return Err(
            refused("INPUT_INVALID", format_missing_questions(&all_missing))
                .field("/questions")
                .hint(atip::Hint::text(
                    "pass `--questions <FILE>` supplying non-empty question text (or `kind: legend` / `answered`) for every `[미결]` marker",
                )),
        );
    }
    if let Some(p) = first_missing_owner {
        return Err(refused(
            "INPUT_INVALID",
            format!("`{p}` requires `--owner <NAME>` (frontmatter has no `owner:` field)"),
        )
        .field("/owner")
        .hint(atip::Hint::text(
            "pass `--owner <NAME>` or set `owner:` in the document's YAML frontmatter",
        )));
    }
    if let Some(p) = first_missing_due {
        return Err(refused(
            "INPUT_INVALID",
            format!("`{p}` requires `--due <TEXT>` for newly generated `#open-questions` rows"),
        )
        .field("/due")
        .hint(atip::Hint::text(
            "pass `--due <TEXT>` (e.g. `--due 2027-01-15`) alongside the document paths",
        )));
    }

    let dry_run = args.dry_run.dry_run;
    let mut files = Vec::with_capacity(planned.len());
    let mut files_changed = 0usize;
    let mut assumptions_numbered = 0usize;
    let mut assumption_ids_created = 0usize;
    let mut open_questions_numbered = 0usize;
    let mut open_question_ids_created = 0usize;
    let mut table_rows_added = 0usize;
    let mut skipped_legend = 0usize;
    let mut skipped_answered = 0usize;

    for (path, new_text, summary) in planned {
        if summary.changed {
            files_changed += 1;
            if !dry_run {
                std::fs::write(path, new_text).map_err(|e| {
                    failed(
                        "WRITE_FAILED",
                        format!("cannot write numbered document `{}`: {e}", path.display()),
                    )
                })?;
            }
        }
        assumptions_numbered += summary.assumptions_numbered;
        assumption_ids_created += summary.assumption_ids_created;
        open_questions_numbered += summary.open_questions_numbered;
        open_question_ids_created += summary.open_question_ids_created;
        table_rows_added += summary.table_rows_added;
        skipped_legend += summary.skipped_legend;
        skipped_answered += summary.skipped_answered;
        files.push(summary);
    }

    Ok(DocsNumberReport {
        dry_run,
        unchanged: files_changed == 0,
        files_processed: files.len(),
        files_changed,
        assumptions_numbered,
        assumption_ids_created,
        open_questions_numbered,
        open_question_ids_created,
        table_rows_added,
        skipped_legend,
        skipped_answered,
        files,
    })
}

fn print_human(report: &DocsNumberReport) {
    let verb = if report.dry_run {
        "would update"
    } else {
        "updated"
    };
    println!(
        "docs number: {verb} {}/{} file(s) — assumptions: {} ({} id(s)), open questions: {} ({} id(s)), rows added: {}, skipped legend: {}, skipped answered: {}",
        report.files_changed,
        report.files_processed,
        report.assumptions_numbered,
        report.assumption_ids_created,
        report.open_questions_numbered,
        report.open_question_ids_created,
        report.table_rows_added,
        report.skipped_legend,
        report.skipped_answered,
    );
    for f in &report.files {
        let state = if !f.changed {
            "unchanged"
        } else if report.dry_run {
            "would change"
        } else {
            "changed"
        };
        println!(
            "  {} ({state}) — assumptions: {} ({} id(s)), open: {} ({} id(s)), rows: {}",
            f.path,
            f.assumptions_numbered,
            f.assumption_ids_created,
            f.open_questions_numbered,
            f.open_question_ids_created,
            f.table_rows_added,
        );
    }
}

/// CLI entrypoint for `canon docs number`.
pub(crate) fn run(args: &DocsNumberArgs) -> u8 {
    match build(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("docs number", &report);
                return 0;
            }
            print_human(&report);
            0
        }
        Err(e) => e.emit("canon docs number", args.json),
    }
}
