//! Mechanical tracking-ID numbering for `design-doc/1` certainty markers (`[가정]` / `[미결]`).
//!
//! Used by `canon docs number` to attach `TBR-NN` tracking IDs to untracked markers and append
//! matching rows to the chapter's `{#open-questions}` table:
//! - `[가정]` markers in the same nearest `{#...}` section share one `TBR-NN` ID.
//! - `[미결]` markers each require an explicit question (provided via `--questions`); markers with
//!   no question text are refused rather than given empty rows. Entries sharing a non-empty `group`
//!   in the same document share one `TBR-NN` ID.
//! - Already-numbered markers are left untouched and re-running on an already-numbered document
//!   produces byte-identical output.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::design_doc::{
    SectionBlock, collect_fenced_mask, compile, find_sections, is_table_separator,
    parse_frontmatter, split_table_cells, trim_excerpt,
};

/// Classification of a `[미결]` entry supplied via `--questions`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    /// Active open question that receives a `TBR-NN` ID and a row in `{#open-questions}`.
    #[default]
    Open,
    /// Explanatory legend mention (e.g. defining what `[가정]` / `[미결]` mean); left untouched.
    Legend,
    /// Marker whose question has already been answered elsewhere; left untouched for manual review.
    Answered,
}

/// One supplied entry for matching an untracked `[미결]` marker (or skipping a legend/answered one).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuestionEntry {
    /// Target document path (exact, normalized suffix, or unique basename). Optional when single-file.
    #[serde(default)]
    pub file: Option<String>,
    /// 1-based line number of the marker.
    #[serde(default)]
    pub line: Option<usize>,
    /// Nearest section anchor (without `#`).
    #[serde(default)]
    pub anchor: Option<String>,
    /// Line excerpt used to disambiguate multiple markers on the same line or fallback when line is omitted.
    #[serde(default)]
    pub excerpt: Option<String>,
    /// Classification (`open`, `legend`, `answered`). Defaults to `open`.
    #[serde(default)]
    pub kind: QuestionKind,
    /// Question text recorded in `{#open-questions}` (required non-empty for `kind: open`).
    #[serde(default)]
    pub question: Option<String>,
    /// Reason or context recorded in `{#open-questions}`.
    #[serde(default)]
    pub reason: Option<String>,
    /// Optional group key: multiple `open` markers with the same group in one file share one `TBR-NN`.
    #[serde(default)]
    pub group: Option<String>,
    /// Optional per-entry owner override.
    #[serde(default)]
    pub owner: Option<String>,
    /// Optional per-entry due date / condition override.
    #[serde(default)]
    pub due: Option<String>,
    /// Reference to the decision that already answered this marker (when `kind: answered`).
    #[serde(default, alias = "answered_by")]
    pub answered_by: Option<String>,
}

/// Options for [`number_design_doc`].
#[derive(Debug, Clone, Default)]
pub struct NumberDocOptions<'a> {
    /// Default owner for new `{#open-questions}` rows (falls back to frontmatter `owner:`).
    pub owner: Option<&'a str>,
    /// Default due date or condition for new `{#open-questions}` rows.
    pub due: Option<&'a str>,
    /// Supplied question entries for `[미결]` (and optional `legend`/`answered` markers).
    pub questions: &'a [QuestionEntry],
}

/// One `[미결]` marker that lacked a non-empty question text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MissingQuestion {
    pub path: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub excerpt: String,
}

/// Refusal returned when a document cannot be numbered without missing required inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumberDocError {
    MissingOwner { path: String },
    MissingDue { path: String },
    MissingQuestions(Vec<MissingQuestion>),
}

/// Summary of numbering performed on one design document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NumberDocSummary {
    pub path: String,
    pub changed: bool,
    pub assumptions_numbered: usize,
    pub assumption_ids_created: usize,
    pub open_questions_numbered: usize,
    pub open_question_ids_created: usize,
    pub table_rows_added: usize,
    pub skipped_legend: usize,
    pub skipped_answered: usize,
    pub created_open_questions_section: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assigned_ids: Vec<String>,
}

/// Output of [`number_design_doc`]: transformed text plus structured summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberDocOutput {
    pub text: String,
    pub summary: NumberDocSummary,
}

#[derive(Debug, Clone)]
struct NewTableRow {
    id: String,
    question: String,
    reason: String,
    owner: String,
    due: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkerKind {
    Assumption,
    OpenQuestion,
}

#[derive(Debug, Clone)]
struct AnchorSection {
    key: String,
    anchor: Option<String>,
    title: String,
}

struct NumberRegexes {
    tbr_id: Regex,
    html_anchor: Regex,
    leading_tbr: Regex,
}

fn num_rx() -> &'static NumberRegexes {
    static RX: LazyLock<NumberRegexes> = LazyLock::new(|| NumberRegexes {
        tbr_id: Regex::new(r"\bTBR-(\d+)\b").expect("valid tbr_id regex"),
        html_anchor: Regex::new(r#"^\s*<a\s+id="([^"]+)">"#).expect("valid html_anchor regex"),
        leading_tbr: Regex::new(r"^\s*`?(TBR-\d+)`?").expect("valid leading_tbr regex"),
    });
    &RX
}

fn normalize_path(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

fn file_matches(entry_file: Option<&str>, target_path: &str) -> bool {
    let Some(raw) = entry_file.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let e = normalize_path(raw);
    let t = normalize_path(target_path);
    if e == t {
        return true;
    }
    if t.ends_with(&format!("/{e}")) || e.ends_with(&format!("/{t}")) {
        return true;
    }
    let e_base = e.rsplit('/').next().unwrap_or(&e);
    let t_base = t.rsplit('/').next().unwrap_or(&t);
    !e.contains('/') && e_base == t_base
}

fn build_line_anchor_sections(
    lines: &[&str],
    body_start_idx: usize,
    fenced: &[bool],
) -> Vec<AnchorSection> {
    let nrx = num_rx();
    let rx = compile();
    let mut result = Vec::with_capacity(lines.len());
    let mut cur = AnchorSection {
        key: "document".to_string(),
        anchor: None,
        title: "문서 본문".to_string(),
    };
    let mut pending_html_anchor: Option<String> = None;

    for (idx, line) in lines.iter().enumerate() {
        if idx < body_start_idx {
            result.push(cur.clone());
            continue;
        }
        if !fenced[idx] {
            if let Some(cap) = nrx.html_anchor.captures(line)
                && let Some(m) = cap.get(1)
            {
                pending_html_anchor = Some(m.as_str().to_string());
            }
            if let Some(caps) = rx.heading.captures(line) {
                let raw_title = caps.get(2).map_or("", |m| m.as_str());
                let explicit_anchor = rx
                    .anchor
                    .captures(raw_title)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().to_string());
                let clean_title = rx.anchor.replace(raw_title, "").trim().to_string();
                let resolved_anchor = explicit_anchor.or_else(|| pending_html_anchor.take());
                if let Some(anchor) = resolved_anchor {
                    cur = AnchorSection {
                        key: anchor.clone(),
                        anchor: Some(anchor),
                        title: clean_title,
                    };
                } else if cur.anchor.is_none() {
                    // No `{#...}` anchor seen yet: track nearest heading title.
                    cur = AnchorSection {
                        key: clean_title.clone(),
                        anchor: None,
                        title: clean_title,
                    };
                }
                pending_html_anchor = None;
            }
        }
        result.push(cur.clone());
    }
    result
}

fn sanitize_table_cell(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

fn format_tbr_id(n: usize) -> String {
    format!("TBR-{n:02}")
}

fn strip_tbr_ids(text: &str) -> String {
    let nrx = num_rx();
    let without = nrx.tbr_id.replace_all(text, "");
    without.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn excerpt_matches(line_text: &str, excerpt: &str) -> bool {
    let trimmed = excerpt.trim();
    if trimmed.is_empty() {
        return false;
    }
    if line_text.contains(trimmed) {
        return true;
    }
    let norm_line = strip_tbr_ids(line_text);
    let norm_ex = strip_tbr_ids(trimmed);
    !norm_ex.is_empty() && norm_line.contains(&norm_ex)
}

fn match_question_entry(
    entries: &[QuestionEntry],
    consumed: &mut [bool],
    target_path: &str,
    line_no: usize,
    anchor: Option<&str>,
    line_text: &str,
    marker_kind: MarkerKind,
) -> Option<usize> {
    // 1. Exact file + exact line:
    //    - First match an entry whose explicit `excerpt` appears in `line_text`.
    //    - Otherwise match an entry with no `excerpt` (line-only mapping).
    //    - Never force-match an entry whose explicit `excerpt` contradicts `line_text`,
    //      so a ±1 line shift does not cross-consume the neighboring row before Tier 2 runs.
    let line_candidates: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            !consumed[*i]
                && file_matches(e.file.as_deref(), target_path)
                && e.line == Some(line_no)
                && (marker_kind == MarkerKind::OpenQuestion || e.kind == QuestionKind::Legend)
        })
        .map(|(i, _)| i)
        .collect();
    if !line_candidates.is_empty() {
        if let Some(&idx) = line_candidates.iter().find(|&&i| {
            entries[i]
                .excerpt
                .as_deref()
                .is_some_and(|ex| excerpt_matches(line_text, ex))
        }) {
            if entries[idx].kind != QuestionKind::Legend {
                consumed[idx] = true;
            }
            return Some(idx);
        }
        if let Some(&idx) = line_candidates.iter().find(|&&i| {
            entries[i]
                .excerpt
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty)
        }) {
            if entries[idx].kind != QuestionKind::Legend {
                consumed[idx] = true;
            }
            return Some(idx);
        }
    }

    // 2. Excerpt match (also handles line-number shifts when `line` was recorded against an earlier revision).
    let excerpt_match = entries
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            !consumed[*i]
                && file_matches(e.file.as_deref(), target_path)
                && (marker_kind == MarkerKind::OpenQuestion || e.kind == QuestionKind::Legend)
                && e.excerpt
                    .as_deref()
                    .is_some_and(|ex| excerpt_matches(line_text, ex))
        })
        .min_by_key(|(_, e)| e.line.map_or(usize::MAX, |l| l.abs_diff(line_no)))
        .map(|(i, _)| i);
    if let Some(idx) = excerpt_match {
        if entries[idx].kind != QuestionKind::Legend {
            consumed[idx] = true;
        }
        return Some(idx);
    }

    // 3. Anchor match with line & excerpt omitted.
    if let Some(anc) = anchor
        && let Some(idx) = entries.iter().enumerate().position(|(i, e)| {
            !consumed[i]
                && file_matches(e.file.as_deref(), target_path)
                && (marker_kind == MarkerKind::OpenQuestion || e.kind == QuestionKind::Legend)
                && e.line.is_none()
                && e.excerpt
                    .as_deref()
                    .map(str::trim)
                    .is_none_or(str::is_empty)
                && e.anchor.as_deref().map(str::trim) == Some(anc)
        })
    {
        if entries[idx].kind != QuestionKind::Legend {
            consumed[idx] = true;
        }
        return Some(idx);
    }

    None
}

struct OpenQuestionsTable {
    header_idx: usize,
    last_row_idx: usize,
    headers: Vec<String>,
}

fn find_open_questions_section(sections: &[SectionBlock]) -> Option<&SectionBlock> {
    sections
        .iter()
        .find(|s| s.anchor.as_deref() == Some("open-questions"))
        .or_else(|| {
            sections
                .iter()
                .find(|s| s.anchor.as_deref() == Some("open"))
        })
}

fn find_table_in_section(
    lines: &[String],
    fenced: &[bool],
    sec: &SectionBlock,
) -> Option<OpenQuestionsTable> {
    let start = sec.start_line.saturating_sub(1);
    let end = sec.end_line.min(lines.len());
    let mut idx = start;
    while idx + 1 < end {
        if fenced[idx] {
            idx += 1;
            continue;
        }
        if let Some(headers) = split_table_cells(&lines[idx])
            && let Some(sep) = split_table_cells(&lines[idx + 1])
            && is_table_separator(&sep)
        {
            let mut last_row = idx + 1;
            let mut r = idx + 2;
            while r < end && !fenced[r] {
                if split_table_cells(&lines[r]).is_some() {
                    last_row = r;
                    r += 1;
                } else {
                    break;
                }
            }
            return Some(OpenQuestionsTable {
                header_idx: idx,
                last_row_idx: last_row,
                headers,
            });
        }
        idx += 1;
    }
    None
}

fn format_row_for_headers(headers: &[String], row: &NewTableRow) -> String {
    let lower: Vec<String> = headers.iter().map(|h| h.to_lowercase()).collect();
    let id_col = lower
        .iter()
        .position(|h| h == "id" || h.contains("id") || h.contains("번호") || h.contains("미결"));
    let owner_col = lower
        .iter()
        .position(|h| h.contains("담당") || h.contains("답할") || h.contains("owner"));
    let due_col = lower
        .iter()
        .position(|h| h.contains("기한") || h.contains("due") || h.contains("해소"));
    let reason_col = lower.iter().position(|h| {
        h.contains("까닭")
            || h.contains("사유")
            || h.contains("이유")
            || h.contains("reason")
            || h.contains("가정")
    });
    let question_col = lower.iter().position(|h| {
        h.contains("질문")
            || h.contains("내용")
            || h.contains("쟁점")
            || h.contains("물음")
            || h.contains("question")
            || h.contains("item")
    });

    let mut cells = vec!["-".to_string(); headers.len()];
    if let Some(c) = id_col {
        cells[c].clone_from(&row.id);
    }
    if let Some(c) = question_col {
        if id_col.is_none() {
            cells[c] = format!("{}: {}", row.id, row.question);
        } else {
            cells[c].clone_from(&row.question);
        }
    } else if let Some(first_free) = (0..headers.len()).find(|&i| {
        Some(i) != id_col && Some(i) != owner_col && Some(i) != due_col && Some(i) != reason_col
    }) {
        cells[first_free].clone_from(&row.question);
    }
    if let Some(c) = reason_col
        && Some(c) != question_col
    {
        cells[c].clone_from(&row.reason);
    }
    if let Some(c) = owner_col {
        cells[c].clone_from(&row.owner);
    }
    if let Some(c) = due_col {
        cells[c].clone_from(&row.due);
    }
    format!("| {} |", cells.join(" | "))
}

/// Number untracked `[가정]` and `[미결]` certainty markers in one design document and append
/// corresponding rows to its `{#open-questions}` table.
pub fn number_design_doc(
    path: &str,
    text: &str,
    options: &NumberDocOptions<'_>,
) -> Result<NumberDocOutput, NumberDocError> {
    let rx = compile();
    let nrx = num_rx();

    let has_bom = text.starts_with('\u{feff}');
    let stripped = text.trim_start_matches('\u{feff}');
    let use_crlf = stripped.contains("\r\n");
    let had_trailing_newline = stripped.ends_with('\n');

    let raw_lines: Vec<&str> = stripped.lines().collect();
    let fm = parse_frontmatter(&raw_lines);
    let body_start_idx = fm.end_line;
    let fenced = collect_fenced_mask(&raw_lines);
    let sections = find_sections(&raw_lines, body_start_idx, &fenced);
    let line_sections = build_line_anchor_sections(&raw_lines, body_start_idx, &fenced);

    // Resolve default owner: CLI `--owner` overrides YAML frontmatter `owner:`.
    let fm_owner = fm
        .yaml
        .as_ref()
        .and_then(|y| y.get("owner"))
        .and_then(serde_yaml::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let default_owner = options
        .owner
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(fm_owner);
    let default_due = options.due.map(str::trim).filter(|s| !s.is_empty());

    // Pre-scan existing `TBR-NN` IDs across the whole body so new IDs never collide,
    // and remember any existing tracked `[가정] TBR-NN` per section so new `[가정]` in the
    // same section reuses it cleanly.
    let mut max_tbr: usize = 0;
    let mut section_assumption_id: BTreeMap<String, String> = BTreeMap::new();

    for (idx, line) in raw_lines.iter().enumerate().skip(body_start_idx) {
        if fenced[idx] {
            continue;
        }
        for cap in nrx.tbr_id.captures_iter(line) {
            if let Some(num_m) = cap.get(1)
                && let Ok(n) = num_m.as_str().parse::<usize>()
            {
                max_tbr = max_tbr.max(n);
            }
        }
        for m in rx.tbr_bare.find_iter(line) {
            if !m.as_str().contains("가정") {
                continue;
            }
            let after = &line[m.end()..];
            if let Some(cap) = nrx.leading_tbr.captures(after)
                && let Some(id_m) = cap.get(1)
            {
                let sec_key = line_sections[idx].key.clone();
                section_assumption_id
                    .entry(sec_key)
                    .or_insert_with(|| id_m.as_str().to_string());
            }
        }
    }

    let mut consumed = vec![false; options.questions.len()];
    let mut group_id: BTreeMap<String, String> = BTreeMap::new();
    let mut new_rows: Vec<NewTableRow> = Vec::new();
    let mut missing_questions: Vec<MissingQuestion> = Vec::new();
    let mut missing_owner = false;
    let mut missing_due = false;

    let mut assumptions_numbered = 0usize;
    let mut assumption_ids_created = 0usize;
    let mut open_questions_numbered = 0usize;
    let mut open_question_ids_created = 0usize;
    let mut skipped_legend = 0usize;
    let mut skipped_answered = 0usize;
    let mut assigned_ids: Vec<String> = Vec::new();

    let mut out_lines: Vec<String> = raw_lines.iter().map(|s| (*s).to_string()).collect();

    for (idx, line) in raw_lines.iter().enumerate().skip(body_start_idx) {
        if fenced[idx] {
            continue;
        }
        let line_no = idx + 1;
        let sec = &line_sections[idx];

        let mut insertions: Vec<(usize, String)> = Vec::new();

        for m in rx.tbr_bare.find_iter(line) {
            let after = &line[m.end()..];
            if m.as_str() == "TBR"
                && after.starts_with('-')
                && after.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
            {
                continue;
            }
            if rx.tracking_after.is_match(after) {
                continue;
            }

            let kind = if m.as_str().contains("가정") {
                MarkerKind::Assumption
            } else {
                MarkerKind::OpenQuestion
            };

            match kind {
                MarkerKind::Assumption => {
                    if let Some(entry_idx) = match_question_entry(
                        options.questions,
                        &mut consumed,
                        path,
                        line_no,
                        sec.anchor.as_deref(),
                        line,
                        MarkerKind::Assumption,
                    ) && options.questions[entry_idx].kind == QuestionKind::Legend
                    {
                        skipped_legend += 1;
                        continue;
                    }

                    let id = if let Some(existing) = section_assumption_id.get(&sec.key) {
                        existing.clone()
                    } else {
                        max_tbr += 1;
                        let new_id = format_tbr_id(max_tbr);
                        let owner = if let Some(o) = default_owner {
                            o.to_string()
                        } else {
                            missing_owner = true;
                            String::new()
                        };
                        let due = if let Some(d) = default_due {
                            d.to_string()
                        } else {
                            missing_due = true;
                            String::new()
                        };
                        let label = match &sec.anchor {
                            Some(a) => format!("[{}](#{}) 절의 가정 확인", sec.title, a),
                            None => format!("{} 절의 가정 확인", sec.title),
                        };
                        new_rows.push(NewTableRow {
                            id: new_id.clone(),
                            question: sanitize_table_cell(&label),
                            reason: "오너가 정한 설계 가정(확인 전)".to_string(),
                            owner: sanitize_table_cell(&owner),
                            due: sanitize_table_cell(&due),
                        });
                        section_assumption_id.insert(sec.key.clone(), new_id.clone());
                        assumption_ids_created += 1;
                        assigned_ids.push(new_id.clone());
                        new_id
                    };

                    insertions.push((m.end(), format!(" {id}")));
                    assumptions_numbered += 1;
                }
                MarkerKind::OpenQuestion => {
                    let matched = match_question_entry(
                        options.questions,
                        &mut consumed,
                        path,
                        line_no,
                        sec.anchor.as_deref(),
                        line,
                        MarkerKind::OpenQuestion,
                    );
                    let Some(entry_idx) = matched else {
                        missing_questions.push(MissingQuestion {
                            path: path.to_string(),
                            line: line_no,
                            section: sec.anchor.clone().or_else(|| Some(sec.title.clone())),
                            excerpt: trim_excerpt(line),
                        });
                        continue;
                    };
                    let entry = &options.questions[entry_idx];
                    match entry.kind {
                        QuestionKind::Legend => {
                            skipped_legend += 1;
                        }
                        QuestionKind::Answered => {
                            skipped_answered += 1;
                        }
                        QuestionKind::Open => {
                            let Some(question_text) = entry
                                .question
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            else {
                                missing_questions.push(MissingQuestion {
                                    path: path.to_string(),
                                    line: line_no,
                                    section: sec.anchor.clone().or_else(|| Some(sec.title.clone())),
                                    excerpt: trim_excerpt(line),
                                });
                                continue;
                            };

                            let group_key = entry
                                .group
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty());
                            let id = if let Some(gk) = group_key
                                && let Some(existing) = group_id.get(gk)
                            {
                                existing.clone()
                            } else {
                                max_tbr += 1;
                                let new_id = format_tbr_id(max_tbr);
                                let owner = if let Some(o) = entry
                                    .owner
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .or(default_owner)
                                {
                                    o.to_string()
                                } else {
                                    missing_owner = true;
                                    String::new()
                                };
                                let due = if let Some(d) = entry
                                    .due
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .or(default_due)
                                {
                                    d.to_string()
                                } else {
                                    missing_due = true;
                                    String::new()
                                };
                                let reason = entry
                                    .reason
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or("미결 항목");
                                new_rows.push(NewTableRow {
                                    id: new_id.clone(),
                                    question: sanitize_table_cell(question_text),
                                    reason: sanitize_table_cell(reason),
                                    owner: sanitize_table_cell(&owner),
                                    due: sanitize_table_cell(&due),
                                });
                                if let Some(gk) = group_key {
                                    group_id.insert(gk.to_string(), new_id.clone());
                                }
                                open_question_ids_created += 1;
                                assigned_ids.push(new_id.clone());
                                new_id
                            };

                            insertions.push((m.end(), format!(" {id}")));
                            open_questions_numbered += 1;
                        }
                    }
                }
            }
        }

        if !insertions.is_empty() {
            let mut updated = line.to_string();
            for (pos, text_to_insert) in insertions.into_iter().rev() {
                updated.insert_str(pos, &text_to_insert);
            }
            out_lines[idx] = updated;
        }
    }

    if !missing_questions.is_empty() {
        return Err(NumberDocError::MissingQuestions(missing_questions));
    }
    if missing_owner {
        return Err(NumberDocError::MissingOwner {
            path: path.to_string(),
        });
    }
    if missing_due {
        return Err(NumberDocError::MissingDue {
            path: path.to_string(),
        });
    }

    // Check if an existing `{#open-questions}` table is missing required owner/due columns.
    let open_sec = find_open_questions_section(&sections);
    let existing_table = open_sec.and_then(|s| find_table_in_section(&out_lines, &fenced, s));
    let mut table_repaired = false;

    let mut effective_headers: Option<(usize, usize, Vec<String>)> = None;
    if let Some(tbl) = existing_table {
        let lower: Vec<String> = tbl.headers.iter().map(|h| h.to_lowercase()).collect();
        let has_owner = lower
            .iter()
            .any(|h| h.contains("담당") || h.contains("답할") || h.contains("owner"));
        let has_due = lower
            .iter()
            .any(|h| h.contains("기한") || h.contains("due") || h.contains("해소"));
        let mut headers = tbl.headers.clone();
        if !has_owner || !has_due {
            let add_owner = !has_owner;
            let add_due = !has_due;
            if add_owner && default_owner.is_none() {
                return Err(NumberDocError::MissingOwner {
                    path: path.to_string(),
                });
            }
            if add_due && default_due.is_none() {
                return Err(NumberDocError::MissingDue {
                    path: path.to_string(),
                });
            }
            let fill_owner = sanitize_table_cell(default_owner.unwrap_or("-"));
            let fill_due = sanitize_table_cell(default_due.unwrap_or("-"));
            if add_owner {
                headers.push("담당".to_string());
            }
            if add_due {
                headers.push("해소 기한".to_string());
            }
            out_lines[tbl.header_idx] = format!("| {} |", headers.join(" | "));
            let sep_cells = split_table_cells(&out_lines[tbl.header_idx + 1]).unwrap_or_default();
            let mut new_sep = sep_cells;
            if add_owner {
                new_sep.push("---".to_string());
            }
            if add_due {
                new_sep.push("---".to_string());
            }
            out_lines[tbl.header_idx + 1] = format!("| {} |", new_sep.join(" | "));
            for row_line in out_lines
                .iter_mut()
                .take(tbl.last_row_idx + 1)
                .skip(tbl.header_idx + 2)
            {
                if let Some(mut cells) = split_table_cells(row_line) {
                    if add_owner {
                        cells.push(fill_owner.clone());
                    }
                    if add_due {
                        cells.push(fill_due.clone());
                    }
                    *row_line = format!("| {} |", cells.join(" | "));
                }
            }
            table_repaired = true;
        }
        effective_headers = Some((tbl.header_idx, tbl.last_row_idx, headers));
    }

    let mut created_open_questions_section = false;
    let table_rows_added = new_rows.len();

    if !new_rows.is_empty() {
        if let Some((_hdr_idx, last_row_idx, headers)) = effective_headers {
            let formatted: Vec<String> = new_rows
                .iter()
                .map(|r| format_row_for_headers(&headers, r))
                .collect();
            let insert_at = last_row_idx + 1;
            out_lines.splice(insert_at..insert_at, formatted);
        } else if let Some(sec) = open_sec {
            // Section exists without a table: insert standard 5-column table at the end of the section.
            let mut block = Vec::with_capacity(new_rows.len() + 3);
            let insert_at = sec.end_line.min(out_lines.len());
            if insert_at > 0 && !out_lines[insert_at - 1].trim().is_empty() {
                block.push(String::new());
            }
            block.push("| ID | 질문 | 까닭 | 담당 | 해소 기한 |".to_string());
            block.push("| --- | --- | --- | --- | --- |".to_string());
            for row in &new_rows {
                block.push(format!(
                    "| {} | {} | {} | {} | {} |",
                    row.id, row.question, row.reason, row.owner, row.due
                ));
            }
            if insert_at < out_lines.len() && !out_lines[insert_at].trim().is_empty() {
                block.push(String::new());
            }
            out_lines.splice(insert_at..insert_at, block);
        } else {
            // No `{#open-questions}` section at all: append at EOF.
            created_open_questions_section = true;
            while out_lines.last().is_some_and(|l| l.trim().is_empty()) {
                out_lines.pop();
            }
            if !out_lines.is_empty() {
                out_lines.push(String::new());
            }
            out_lines.push("## 열린 점 {#open-questions}".to_string());
            out_lines.push(String::new());
            out_lines.push("| ID | 질문 | 까닭 | 담당 | 해소 기한 |".to_string());
            out_lines.push("| --- | --- | --- | --- | --- |".to_string());
            for row in &new_rows {
                out_lines.push(format!(
                    "| {} | {} | {} | {} | {} |",
                    row.id, row.question, row.reason, row.owner, row.due
                ));
            }
        }
    }

    let changed = assumptions_numbered > 0 || open_questions_numbered > 0 || table_repaired;
    let final_text = if changed {
        let sep = if use_crlf { "\r\n" } else { "\n" };
        let mut joined = out_lines.join(sep);
        if had_trailing_newline || !joined.is_empty() {
            joined.push_str(sep);
        }
        if has_bom {
            format!("\u{feff}{joined}")
        } else {
            joined
        }
    } else {
        text.to_string()
    };

    Ok(NumberDocOutput {
        text: final_text,
        summary: NumberDocSummary {
            path: path.to_string(),
            changed,
            assumptions_numbered,
            assumption_ids_created,
            open_questions_numbered,
            open_question_ids_created,
            table_rows_added,
            skipped_legend,
            skipped_answered,
            created_open_questions_section,
            assigned_ids,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design_doc::{DesignDocOptions, RULE_NO_UNTRACKED_TBR, check_design_doc};

    #[test]
    fn groups_assumptions_by_nearest_anchor_and_is_idempotent() {
        let doc = "\
---
schema: design-doc/1
doc_id: acme-01-auth
kind: design-doc
entity: auth
owner: auth-owner
---

## 범위 {#scope}

설명.

## 용어 {#terms}

- 토큰: 세션 토큰.

## 로그인 {#login}

첫 번째 가정이다 `[가정]`.

### 세부 동작

같은 절의 두 번째 가정이다 [가정].

## 로그아웃 {#logout}

다른 절의 가정이다 `[가정]`.
";
        let opts = NumberDocOptions {
            owner: None,
            due: Some("2027-01-15"),
            questions: &[],
        };
        let out = number_design_doc("docs/01-auth.md", doc, &opts).expect("number");
        assert!(out.summary.changed);
        assert_eq!(out.summary.assumptions_numbered, 3);
        assert_eq!(out.summary.assumption_ids_created, 2);
        assert_eq!(out.summary.table_rows_added, 2);
        assert!(out.summary.created_open_questions_section);
        assert!(out.text.contains("첫 번째 가정이다 `[가정]` TBR-01."));
        assert!(
            out.text
                .contains("같은 절의 두 번째 가정이다 [가정] TBR-01.")
        );
        assert!(out.text.contains("다른 절의 가정이다 `[가정]` TBR-02."));
        assert!(out.text.contains("## 열린 점 {#open-questions}"));
        assert!(
            out.text
                .contains("| TBR-01 | [로그인](#login) 절의 가정 확인 |")
        );
        assert!(
            out.text
                .contains("| TBR-02 | [로그아웃](#logout) 절의 가정 확인 |")
        );

        // Re-running must be byte-for-byte identical.
        let second = number_design_doc("docs/01-auth.md", &out.text, &opts).expect("idempotent");
        assert!(!second.summary.changed);
        assert_eq!(second.text, out.text);

        // `canon docs check` must report zero `no-untracked-tbr` findings.
        let lint = check_design_doc("docs/01-auth.md", &out.text, &DesignDocOptions::default());
        let tbr_errors: Vec<_> = lint
            .findings
            .iter()
            .filter(|f| f.rule == RULE_NO_UNTRACKED_TBR)
            .collect();
        assert!(
            tbr_errors.is_empty(),
            "unexpected tbr errors: {tbr_errors:?}"
        );
    }

    #[test]
    fn refuses_unmatched_or_empty_open_question() {
        let doc = "## 로그인 {#login}\n\n방식을 정하지 않았다 `[미결]`.\n";
        let err = number_design_doc(
            "docs/01-auth.md",
            doc,
            &NumberDocOptions {
                owner: Some("auth-owner"),
                due: Some("2027-01-15"),
                questions: &[],
            },
        )
        .unwrap_err();
        match err {
            NumberDocError::MissingQuestions(items) => {
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].line, 3);
                assert_eq!(items[0].section.as_deref(), Some("login"));
            }
            other => panic!("expected MissingQuestions, got {other:?}"),
        }

        // Empty question text must also be refused.
        let empty_q = [QuestionEntry {
            file: Some("docs/01-auth.md".to_string()),
            line: Some(3),
            kind: QuestionKind::Open,
            question: Some("   ".to_string()),
            ..Default::default()
        }];
        let err2 = number_design_doc(
            "docs/01-auth.md",
            doc,
            &NumberDocOptions {
                owner: Some("auth-owner"),
                due: Some("2027-01-15"),
                questions: &empty_q,
            },
        )
        .unwrap_err();
        assert!(matches!(err2, NumberDocError::MissingQuestions(v) if v.len() == 1));
    }

    #[test]
    fn numbers_open_questions_respects_groups_legend_answered_and_existing_ids() {
        let doc = "\
## 안내 {#guide}

근거 상태는 `[확정]`, `[가정]`, `[미결]`으로 표시한다.

## 로그인 {#login}

이미 있는 항목 `[미결]` TBR-05.
채널을 정하지 않았다 `[미결]`.
같은 쟁점을 다시 언급한다 `[미결]`.
이미 답이 있는 항목 `[미결]`.

## 열린 점 {#open-questions}

| ID | 질문 | 까닭 | 담당 | 해소 기한 |
| --- | --- | --- | --- | --- |
| TBR-05 | 기존 질문 | 기존 사유 | auth-owner | 2027-01-10 |
";
        let questions = vec![
            QuestionEntry {
                file: Some("01-auth.md".to_string()),
                line: Some(3),
                kind: QuestionKind::Legend,
                ..Default::default()
            },
            QuestionEntry {
                file: Some("01-auth.md".to_string()),
                line: Some(8),
                kind: QuestionKind::Open,
                question: Some("푸시 채널을 무엇으로 쓸 것인가?".to_string()),
                reason: Some("클라이언트 미확정".to_string()),
                group: Some("push-channel".to_string()),
                ..Default::default()
            },
            QuestionEntry {
                file: Some("01-auth.md".to_string()),
                line: Some(9),
                kind: QuestionKind::Open,
                question: Some("푸시 채널을 무엇으로 쓸 것인가?".to_string()),
                group: Some("push-channel".to_string()),
                ..Default::default()
            },
            QuestionEntry {
                file: Some("01-auth.md".to_string()),
                line: Some(10),
                kind: QuestionKind::Answered,
                answered_by: Some("ADR-12".to_string()),
                ..Default::default()
            },
        ];
        let out = number_design_doc(
            "docs/01-auth.md",
            doc,
            &NumberDocOptions {
                owner: Some("auth-owner"),
                due: Some("2027-01-20"),
                questions: &questions,
            },
        )
        .expect("number");
        assert_eq!(out.summary.skipped_legend, 2);
        assert_eq!(out.summary.skipped_answered, 1);
        assert_eq!(out.summary.open_questions_numbered, 2);
        assert_eq!(out.summary.open_question_ids_created, 1);
        assert_eq!(out.summary.assigned_ids, vec!["TBR-06"]);
        assert!(out.text.contains("이미 있는 항목 `[미결]` TBR-05."));
        assert!(out.text.contains("채널을 정하지 않았다 `[미결]` TBR-06."));
        assert!(
            out.text
                .contains("같은 쟁점을 다시 언급한다 `[미결]` TBR-06.")
        );
        assert!(out.text.contains("이미 답이 있는 항목 `[미결]`."));
        assert!(
            out.text
                .contains("| TBR-06 | 푸시 채널을 무엇으로 쓸 것인가? | 클라이언트 미확정 | auth-owner | 2027-01-20 |")
        );
    }

    #[test]
    fn repairs_existing_open_questions_table_missing_owner_and_due() {
        let doc = "\
## 로그인 {#login}

임시 가정 `[가정]`.

## 열린 점 {#open-questions}

| 번호 | 질문 | 권장안 |
| --- | --- | --- |
| Q-01 | 기존 쟁점 | 안 A |
";
        let out = number_design_doc(
            "docs/01-auth.md",
            doc,
            &NumberDocOptions {
                owner: Some("auth-owner"),
                due: Some("2027-01-15"),
                questions: &[],
            },
        )
        .expect("number");
        assert!(
            out.text
                .contains("| 번호 | 질문 | 권장안 | 담당 | 해소 기한 |")
        );
        assert!(
            out.text
                .contains("| Q-01 | 기존 쟁점 | 안 A | auth-owner | 2027-01-15 |")
        );
        assert!(out.text.contains(
            "| TBR-01 | [로그인](#login) 절의 가정 확인 | - | auth-owner | 2027-01-15 |"
        ));
        let lint = check_design_doc("docs/01-auth.md", &out.text, &DesignDocOptions::default());
        assert!(
            lint.findings
                .iter()
                .all(|f| f.rule != RULE_NO_UNTRACKED_TBR),
            "{:?}",
            lint.findings
        );
    }

    #[test]
    fn matches_shifted_adjacent_open_questions_by_excerpt_without_cross_match() {
        // Lines shifted by +1 relative to the recorded question file: line 4 holds row A
        // (recorded at line 3) and line 5 holds row B (recorded at line 4).
        let doc = "\
## 계약 {#contract}

추가된 줄.
| `CONSENT_REQUIRED` | 400 vs 403 | [미결] |
| `CONNECTOR_AUTH_FAILED` | 403 vs 500 | [미결] |
";
        let questions = vec![
            QuestionEntry {
                file: Some("docs/03-contract.md".to_string()),
                line: Some(3),
                excerpt: Some("CONSENT_REQUIRED".to_string()),
                kind: QuestionKind::Open,
                question: Some("CONSENT_REQUIRED의 HTTP 상태를 어떻게 둘 것인가?".to_string()),
                ..Default::default()
            },
            QuestionEntry {
                file: Some("docs/03-contract.md".to_string()),
                line: Some(4),
                excerpt: Some("CONNECTOR_AUTH_FAILED".to_string()),
                kind: QuestionKind::Open,
                question: Some("CONNECTOR_AUTH_FAILED를 어느 코드로 바꿀 것인가?".to_string()),
                ..Default::default()
            },
        ];
        let out = number_design_doc(
            "docs/03-contract.md",
            doc,
            &NumberDocOptions {
                owner: Some("contract-owner"),
                due: Some("2027-01-15"),
                questions: &questions,
            },
        )
        .expect("number");
        assert_eq!(out.summary.open_questions_numbered, 2);
        assert!(
            out.text
                .contains("CONSENT_REQUIRED` | 400 vs 403 | [미결] TBR-01 |")
        );
        assert!(
            out.text
                .contains("CONNECTOR_AUTH_FAILED` | 403 vs 500 | [미결] TBR-02 |")
        );
        assert!(
            out.text
                .contains("| TBR-01 | CONSENT_REQUIRED의 HTTP 상태를 어떻게 둘 것인가? |")
        );
        assert!(
            out.text
                .contains("| TBR-02 | CONNECTOR_AUTH_FAILED를 어느 코드로 바꿀 것인가? |")
        );
    }

    #[test]
    fn idempotent_when_answered_marker_shares_line_with_numbered_assumption() {
        let doc = "\
## 저장 {#records}

| `W` / `L` | 백업 보관 | `W` `[미결]` / `L` `[가정]` |
";
        let questions = vec![QuestionEntry {
            file: Some("docs/08-records.md".to_string()),
            line: Some(3),
            excerpt: Some("| `W` / `L` | 백업 보관 | `W` `[미결]` / `L` `[가정]` |".to_string()),
            kind: QuestionKind::Answered,
            answered_by: Some("ADR-09".to_string()),
            ..Default::default()
        }];
        let opts = NumberDocOptions {
            owner: Some("records-owner"),
            due: Some("2027-01-15"),
            questions: &questions,
        };
        let first = number_design_doc("docs/08-records.md", doc, &opts).expect("first pass");
        assert!(first.summary.changed);
        assert_eq!(first.summary.assumptions_numbered, 1);
        assert_eq!(first.summary.skipped_answered, 1);
        assert!(first.text.contains("`W` `[미결]` / `L` `[가정]` TBR-01 |"));

        let second =
            number_design_doc("docs/08-records.md", &first.text, &opts).expect("second pass");
        assert!(!second.summary.changed);
        assert_eq!(second.text, first.text);
        assert_eq!(second.summary.skipped_answered, 1);
    }

    #[test]
    fn table_repair_preserves_escaped_pipes_and_anchor_legend_is_reusable() {
        let doc = "\
## 표기법 {#legend}

`[가정]`과 `[미결]`은 모두 표기법 설명이다. 두 번째 `[미결]`도 범례다.

## 로그인 {#login}

임시 가정 `[가정]`.

## 열린 점 {#open-questions}

| 번호 | 질문 | 권장안 |
| --- | --- | --- |
| Q-01 | `A \\| B` 선택 | 안 `X \\| Y` |
";
        let questions = vec![QuestionEntry {
            file: Some("01-auth.md".to_string()),
            anchor: Some("legend".to_string()),
            kind: QuestionKind::Legend,
            ..Default::default()
        }];
        let out = number_design_doc(
            "docs/01-auth.md",
            doc,
            &NumberDocOptions {
                owner: Some("auth-owner"),
                due: Some("2027-01-15"),
                questions: &questions,
            },
        )
        .expect("number");
        assert_eq!(out.summary.skipped_legend, 3);
        assert_eq!(out.summary.assumptions_numbered, 1);
        assert!(
            out.text
                .contains("| Q-01 | `A \\| B` 선택 | 안 `X \\| Y` | auth-owner | 2027-01-15 |"),
            "escaped pipes must not be split during table repair:\n{}",
            out.text
        );
    }
}
