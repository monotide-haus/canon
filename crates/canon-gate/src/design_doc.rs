//! Design document structural and grounding linter (`design-doc/*`).
//!
//! Checks a design document (full chapter or feature-section excerpt) against
//! the `design-doc/1` structural rule set:
//! - Chapter-level rules: `design-doc/frontmatter-required`, `design-doc/chapter-structure`
//! - Feature-section rules: `design-doc/required-scenes`, `design-doc/decision-grounded`,
//!   `design-doc/superseded-ground`
//! - Structural hygiene rules: `design-doc/tech-constraint-dated`, `design-doc/no-status-prose`
//!   (structural status slots only: frontmatter keys, status headings, status table columns outside
//!   `{#open-questions}`, and Markdown checkboxes), `design-doc/no-untracked-tbr`,
//!   `design-doc/no-product-code-leak`

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use schemars::JsonSchema;
use serde::Serialize;

pub const RULE_FRONTMATTER_REQUIRED: &str = "design-doc/frontmatter-required";
pub const RULE_CHAPTER_STRUCTURE: &str = "design-doc/chapter-structure";
pub const RULE_REQUIRED_SCENES: &str = "design-doc/required-scenes";
pub const RULE_DECISION_GROUNDED: &str = "design-doc/decision-grounded";
pub const RULE_SUPERSEDED_GROUND: &str = "design-doc/superseded-ground";
pub const RULE_TECH_CONSTRAINT_DATED: &str = "design-doc/tech-constraint-dated";
pub const RULE_NO_STATUS_PROSE: &str = "design-doc/no-status-prose";
pub const RULE_NO_UNTRACKED_TBR: &str = "design-doc/no-untracked-tbr";
pub const RULE_NO_PRODUCT_CODE_LEAK: &str = "design-doc/no-product-code-leak";

/// Severity of a design document finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DesignDocLevel {
    Error,
    Warn,
    Info,
}

/// Configuration for [`check_design_doc`].
#[derive(Debug, Clone, Default)]
pub struct DesignDocOptions {
    /// Skip chapter-level checks (`frontmatter-required`, `chapter-structure`) when checking
    /// a standalone feature-section excerpt.
    pub section_only: bool,
    /// External supersession map (`old_ground_id -> new_ground_id`) for automatic
    /// `design-doc/superseded-ground` detection.
    pub supersedes: BTreeMap<String, String>,
}

/// One diagnostic finding emitted by the design document linter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DesignDocFinding {
    pub rule: String,
    pub level: DesignDocLevel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub line: usize,
    pub excerpt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched: Option<String>,
    pub message: String,
    pub hint: String,
}

/// Aggregate counts and extracted provenance for one checked design document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DesignDocSummary {
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
    pub by_rule: BTreeMap<String, usize>,
    pub feature_sections: usize,
    pub parsed_decisions: usize,
    pub ungrounded_decisions: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cited_grounds: Vec<String>,
}

/// Full lint report for one design document file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DesignDocReport {
    pub path: String,
    pub summary: DesignDocSummary,
    pub findings: Vec<DesignDocFinding>,
}

pub(crate) struct Compiled {
    pub(crate) heading: Regex,
    pub(crate) anchor: Regex,
    pub(crate) ground_id: Regex,
    pub(crate) tbr_bracket_colon: Regex,
    pub(crate) tbr_bare: Regex,
    pub(crate) tbd_word: Regex,
    pub(crate) tracking_after: Regex,
    task_checkbox: Regex,
    tech_constraint: Regex,
    tech_subject: Regex,
    version_ref: Regex,
    date_ref: Regex,
    primary_doc_ref: Regex,
    code_dir_path: Regex,
    code_ext_file: Regex,
    code_line_ref: Regex,
    code_runner: Regex,
    not_applicable: Regex,
    scene_leave: Regex,
    scene_failure: Regex,
    scene_timeout: Regex,
    scene_normal: Regex,
}

pub(crate) fn compile() -> &'static Compiled {
    static COMPILED: LazyLock<Compiled> = LazyLock::new(|| {
        Compiled {
        heading: Regex::new(r"^(#{1,6})\s+(.+?)\s*$").expect("valid heading regex"),
        anchor: Regex::new(r"\{#([A-Za-z0-9_-]+)\}\s*$").expect("valid anchor regex"),
        ground_id: Regex::new(
            r"(?:\b[A-Z][A-Z0-9_-]*-\d+|\b[a-z][a-z0-9]*_[0-9a-f]{8,}|[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+#\d+|\bdecision:[A-Za-z0-9_./-]+)",
        )
        .expect("valid ground_id regex"),
        tbr_bracket_colon: Regex::new(r"\[(가정|미결|TBR)\s*:[^\]]*\]")
            .expect("valid tbr_bracket_colon regex"),
        tbr_bare: Regex::new(r"`?\[(가정|미결)\]`?|\bTBR\b").expect("valid tbr_bare regex"),
        tbd_word: Regex::new(r"\bTBD\b").expect("valid tbd_word regex"),
        tracking_after: Regex::new(
            r"^\s*(?:`?(?:TBR-\d+|Q\d+|[A-Z][A-Z0-9_-]*-\d+|[a-z][a-z0-9]*_[0-9a-f]{8,})`?|\[[^\]]*\]\(#open-questions\))",
        )
        .expect("valid tracking_after regex"),
        task_checkbox: Regex::new(r"^\s*[-*]\s+\[[ xX]\]\s+").expect("valid task_checkbox regex"),
        tech_constraint: Regex::new(
            r"(?:미지원|지원하지\s*않|불가능하다|불가하다|쓸\s*수\s*없다|못\s*쓴다|\bnot\s+supported\b|\bunsupported\b|\bcannot\s+support\b)",
        )
        .expect("valid tech_constraint regex"),
        tech_subject: Regex::new(
            r"(?i)(?:(?:^|[^A-Za-z0-9_])(?:iOS|Android|Lynx|WebView|Safari|Chrome|Firefox|macOS|Linux|Windows|SQLite|PostgreSQL|Redis|WebSocket|WebAuthn|Passkey|BLE|NFC|SDK|OS)(?:$|[^A-Za-z0-9_])|브라우저|플랫폼|엔진|라이브러리|기술\s*제약|기술적\s*한계)",
        )
        .expect("valid tech_subject regex"),
        version_ref: Regex::new(r"(?:\bv?\d+\.\d+(?:\.\d+)?\b|판\s*\d+|\bversion\s+\d)")
            .expect("valid version_ref regex"),
        date_ref: Regex::new(r"\b20\d{2}-\d{2}-\d{2}\b").expect("valid date_ref regex"),
        primary_doc_ref: Regex::new(r"(?:https?://|\]\([^)]+\)|(?:docs|spec)/[A-Za-z0-9_./-]+)")
            .expect("valid primary_doc_ref regex"),
        code_dir_path: Regex::new(
            r"(?:^|[\s`'(])((?:apps|modules|crates|packages|src)/[A-Za-z0-9_./-]+)",
        )
        .expect("valid code_dir_path regex"),
        code_ext_file: Regex::new(
            r"(?:^|[\s`'(])([A-Za-z0-9_./-]+\.(?:rs|ts|tsx|js|jsx|mjs|py|go|swift|kt|dart))\b",
        )
        .expect("valid code_ext_file regex"),
        code_line_ref: Regex::new(r"\b[A-Za-z0-9_./-]+\.(?:rs|ts|tsx|js|md):\d+\b")
            .expect("valid code_line_ref regex"),
        code_runner: Regex::new(
            r"(?:^|[\s`'(])((?:bun|cargo|npm|pnpm)\s+(?:apps|packages|crates|src|test|run)[A-Za-z0-9_./ -]*)",
        )
        .expect("valid code_runner regex"),
        not_applicable: Regex::new(r"(?i)not-applicable\s*:\s*\S+")
            .expect("valid not_applicable regex"),
        scene_leave: Regex::new(
            r"(?i)(?:이탈|취소|나감|나가기|누르지\s*않고\s*나가|그만두|회수|\bcancel|\bleave|\babort)",
        )
        .expect("valid scene_leave regex"),
        scene_failure: Regex::new(
            r"(?i)(?:실패|거절|오류|못하면|뜨지\s*않으면|지우지\s*못하면|잃으면|\bfail|\breject|\berror)",
        )
        .expect("valid scene_failure regex"),
        scene_timeout: Regex::new(
            r"(?i)(?:만료|타임아웃|시간이\s*지나|쉰\s*뒤|하루\s*안|시간\s*경과|\btimeout|\bexpir|\bidle)",
        )
        .expect("valid scene_timeout regex"),
        scene_normal: Regex::new(
            r"(?i)(?:장면|정상|시작하면|누르면|발급|가입|열린다|\bnormal\b|\bhappy\b)",
        )
        .expect("valid scene_normal regex"),
    }
    });
    &COMPILED
}

#[derive(Debug, Clone)]
pub(crate) struct SectionBlock {
    pub(crate) level: usize,
    pub(crate) title: String,
    pub(crate) anchor: Option<String>,
    pub(crate) start_line: usize, // 1-based
    pub(crate) end_line: usize,   // 1-based inclusive
}

pub(crate) struct FrontmatterInfo {
    pub(crate) end_line: usize, // 1-based closing `---` line, or 0 if absent
    pub(crate) yaml: Option<serde_yaml::Value>,
    pub(crate) raw_error: Option<String>,
}

const CHAPTER_META_ANCHORS: &[&str] = &[
    "scope",
    "terms",
    "open-questions",
    "open",
    "appendix",
    "spec",
    "sources",
    "not-now",
];

const STATUS_FRONTMATTER_KEYS: &[&str] = &["status", "progress", "implemented", "phase", "state"];

fn is_status_heading_title(title: &str) -> bool {
    let trimmed = title.trim();
    let lower = trimmed.to_lowercase();
    matches!(
        lower.as_str(),
        "status"
            | "current status"
            | "implementation status"
            | "progress"
            | "todo"
            | "work in progress"
    ) || matches!(
        trimmed,
        "현재 상태" | "구현 현황" | "구현 상태" | "진행 현황" | "진행 상태"
    )
}

fn is_status_column_header(header: &str) -> bool {
    let trimmed = header.trim();
    let lower = trimmed.to_lowercase();
    matches!(
        lower.as_str(),
        "status" | "progress" | "implemented" | "implementation status"
    ) || matches!(
        trimmed,
        "상태" | "구현 상태" | "구현 여부" | "진행 상태" | "진행 현황"
    )
}

pub(crate) fn parse_frontmatter(lines: &[&str]) -> FrontmatterInfo {
    if lines.first().map(|s| s.trim()) != Some("---") {
        return FrontmatterInfo {
            end_line: 0,
            yaml: None,
            raw_error: None,
        };
    }
    let Some(close_idx) = lines.iter().enumerate().skip(1).find_map(|(idx, line)| {
        let trimmed = line.trim();
        (trimmed == "---" || trimmed == "...").then_some(idx)
    }) else {
        return FrontmatterInfo {
            end_line: 0,
            yaml: None,
            raw_error: Some("unterminated YAML frontmatter".to_string()),
        };
    };
    let raw = lines[1..close_idx].join("\n");
    match serde_yaml::from_str::<serde_yaml::Value>(&raw) {
        Ok(val) => FrontmatterInfo {
            end_line: close_idx + 1,
            yaml: Some(val),
            raw_error: None,
        },
        Err(err) => FrontmatterInfo {
            end_line: close_idx + 1,
            yaml: None,
            raw_error: Some(format!("invalid YAML frontmatter: {err}")),
        },
    }
}

pub(crate) fn trim_excerpt(line: &str) -> String {
    let trimmed = line.trim();
    const MAX_CHARS: usize = 160;
    if trimmed.chars().count() <= MAX_CHARS {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(MAX_CHARS).collect();
        out.push('…');
        out
    }
}

pub(crate) fn split_table_cells(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
        return None;
    }
    let inner = trimmed.strip_prefix('|')?.strip_suffix('|')?;
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            current.push(ch);
            escaped = true;
            continue;
        }
        if ch == '|' {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    cells.push(current.trim().to_string());
    Some(cells)
}

pub(crate) fn is_table_separator(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells.iter().all(|c| {
            let t = c.trim();
            !t.is_empty() && t.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
        })
}

/// Whether the text after a ground in a `supersedes` cell narrows it to a part, as in `ADR-002: the limit check only`. The rest
/// of such a ground still stands.
fn names_a_part(after: &str) -> bool {
    after
        .trim_start_matches(['`', '*', ')', ']', ' '])
        .strip_prefix([':', '：'])
        // a date after the colon says when, not which part
        .is_some_and(|part| part.trim_start().starts_with(char::is_alphabetic))
}

fn is_tracking_placeholder_id(id: &str) -> bool {
    let upper = id.to_ascii_uppercase();
    upper.starts_with("TBR-") || upper.starts_with("TBD-")
}

fn is_ungrounded_marker(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("ungrounded") || text.contains("근거 번호 없음")
}

pub(crate) fn collect_fenced_mask(lines: &[&str]) -> Vec<bool> {
    let mut fenced = vec![false; lines.len()];
    let mut active: Option<(char, usize)> = None;
    for (idx, line) in lines.iter().enumerate() {
        let bare = line.trim_start_matches([' ', '\t', '>']);
        let fence_mark = if bare.starts_with("```") {
            Some(('`', bare.chars().take_while(|&c| c == '`').count()))
        } else if bare.starts_with("~~~") {
            Some(('~', bare.chars().take_while(|&c| c == '~').count()))
        } else {
            None
        };
        if let Some((open_ch, open_len)) = active {
            fenced[idx] = true;
            if let Some((ch, len)) = fence_mark
                && ch == open_ch
                && len >= open_len
                && bare[len..].trim().is_empty()
            {
                active = None;
            }
        } else if let Some((ch, len)) = fence_mark {
            fenced[idx] = true;
            active = Some((ch, len));
        }
    }
    fenced
}

pub(crate) fn find_sections(
    lines: &[&str],
    body_start_idx: usize,
    fenced: &[bool],
) -> Vec<SectionBlock> {
    let rx = compile();
    let mut sections: Vec<SectionBlock> = Vec::new();
    for (idx, line) in lines.iter().enumerate().skip(body_start_idx) {
        if fenced[idx] {
            continue;
        }
        let Some(caps) = rx.heading.captures(line) else {
            continue;
        };
        let level = caps.get(1).map_or(1, |m| m.as_str().len());
        let raw_title = caps.get(2).map_or("", |m| m.as_str());
        let anchor = rx
            .anchor
            .captures(raw_title)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string());
        let title = rx.anchor.replace(raw_title, "").trim().to_string();
        if let Some(prev) = sections.last_mut() {
            prev.end_line = idx; // 1-based previous line
        }
        sections.push(SectionBlock {
            level,
            title,
            anchor,
            start_line: idx + 1,
            end_line: lines.len(),
        });
    }
    sections
}

fn section_at_line(sections: &[SectionBlock], line_no: usize) -> Option<String> {
    sections
        .iter()
        .rev()
        .find(|s| s.start_line <= line_no)
        .map(|s| s.anchor.clone().unwrap_or_else(|| s.title.clone()))
}

fn is_known_limitations_line(line: &str) -> bool {
    let trimmed = line.trim().trim_matches('*').trim_matches('#').trim();
    let lower = trimmed.to_lowercase();
    trimmed == "알고 있는 한계"
        || trimmed.starts_with("알고 있는 한계")
        || lower == "known limitations"
        || lower.starts_with("known limitations")
}

fn is_contracts_heading(line: &str) -> bool {
    let trimmed = line.trim().trim_matches('*').trim_matches('#').trim();
    let lower = trimmed.to_lowercase();
    trimmed.contains("경계와 계약")
        || trimmed.contains("계약 참조")
        || lower == "contracts"
        || lower.contains("{#contracts}")
        || lower.contains("-contracts}")
}

fn is_subblock_header(line: &str) -> bool {
    let t = line.trim();
    (t.starts_with("**") && t.ends_with("**") && t.len() > 4) || t.starts_with('#')
}

fn collect_frontmatter_decision_ids(yaml: &serde_yaml::Value) -> (bool, Vec<String>) {
    let mut has_key = false;
    let mut ids = Vec::new();
    let Some(map) = yaml.as_mapping() else {
        return (false, ids);
    };
    for key_name in ["decisions", "decisionIds"] {
        if let Some(val) = map.get(serde_yaml::Value::String(key_name.to_string())) {
            has_key = true;
            if let Some(seq) = val.as_sequence() {
                for item in seq {
                    if let Some(s) = item.as_str() {
                        ids.push(s.to_string());
                    }
                }
            }
        }
    }
    if let Some(areas) = map
        .get(serde_yaml::Value::String("design".to_string()))
        .and_then(|v| v.get("areas"))
        .and_then(|v| v.as_sequence())
    {
        for area in areas {
            for key_name in ["decisions", "decisionIds"] {
                if let Some(val) = area.get(key_name) {
                    has_key = true;
                    if let Some(seq) = val.as_sequence() {
                        for item in seq {
                            if let Some(s) = item.as_str() {
                                ids.push(s.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    (has_key, ids)
}

/// Check one design document text against the `design-doc/*` rules.
pub fn check_design_doc(path: &str, text: &str, options: &DesignDocOptions) -> DesignDocReport {
    let rx = compile();
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let fm = parse_frontmatter(&lines);
    let body_start_idx = fm.end_line;
    let fenced = collect_fenced_mask(&lines);
    let sections = find_sections(&lines, body_start_idx, &fenced);

    let mut findings: Vec<DesignDocFinding> = Vec::new();
    let mut cited_grounds: BTreeSet<String> = BTreeSet::new();
    let mut inline_supersedes: BTreeMap<String, String> = options.supersedes.clone();

    // Pre-scan all body ground IDs so we can detect frontmatter drift and build summary.
    for (idx, line) in lines.iter().enumerate().skip(body_start_idx) {
        if fenced[idx] {
            continue;
        }
        for m in rx.ground_id.find_iter(line) {
            let id = m.as_str();
            if !is_tracking_placeholder_id(id) {
                cited_grounds.insert(id.to_string());
            }
        }
    }

    // 1. design-doc/frontmatter-required (chapter level) + frontmatter status-slot check
    if let Some(yaml) = &fm.yaml
        && let Some(map) = yaml.as_mapping()
    {
        for key in STATUS_FRONTMATTER_KEYS {
            if map.contains_key(serde_yaml::Value::String((*key).to_string())) {
                findings.push(DesignDocFinding {
                        rule: RULE_NO_STATUS_PROSE.to_string(),
                        level: DesignDocLevel::Warn,
                        section: None,
                        line: 1,
                        excerpt: format!("frontmatter key `{key}`"),
                        matched: Some((*key).to_string()),
                        message: format!(
                            "frontmatter status slot (`{key}`) tracks implementation progress; keep progress in canon works/board instead of design docs"
                        ),
                        hint: "remove status/progress fields from design-doc frontmatter and track delivery state in canon".to_string(),
                    });
            }
        }
    }

    if !options.section_only {
        if let Some(err) = &fm.raw_error {
            findings.push(DesignDocFinding {
                rule: RULE_FRONTMATTER_REQUIRED.to_string(),
                level: DesignDocLevel::Error,
                section: None,
                line: 1,
                excerpt: lines.first().map_or_else(String::new, |l| trim_excerpt(l)),
                matched: None,
                message: err.clone(),
                hint: "add valid YAML frontmatter with schema: design-doc/1, doc_id, kind: design-doc, entity, owner".to_string(),
            });
        } else if let Some(yaml) = &fm.yaml {
            let mut missing = Vec::new();
            let schema_val = yaml.get("schema").and_then(serde_yaml::Value::as_str);
            if schema_val != Some("design-doc/1") {
                missing.push("schema: design-doc/1");
            }
            for key in ["doc_id", "kind", "entity", "owner"] {
                let present = yaml
                    .get(key)
                    .and_then(serde_yaml::Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                if !present {
                    missing.push(key);
                }
            }
            if yaml.get("kind").and_then(serde_yaml::Value::as_str) != Some("design-doc")
                && !missing.contains(&"kind")
            {
                missing.push("kind: design-doc");
            }
            if !missing.is_empty() {
                findings.push(DesignDocFinding {
                    rule: RULE_FRONTMATTER_REQUIRED.to_string(),
                    level: DesignDocLevel::Error,
                    section: None,
                    line: 1,
                    excerpt: lines.first().map_or_else(String::new, |l| trim_excerpt(l)),
                    matched: Some(missing.join(", ")),
                    message: format!(
                        "frontmatter is missing required design-doc/1 fields: {}",
                        missing.join(", ")
                    ),
                    hint: "set schema: design-doc/1, doc_id, kind: design-doc, entity, and owner in YAML frontmatter".to_string(),
                });
            }

            // Single-source-of-truth check: frontmatter must not duplicate decisions/decisionIds.
            let (has_fm_decisions, fm_ids) = collect_frontmatter_decision_ids(yaml);
            if has_fm_decisions {
                let drift_detail = if fm_ids.is_empty() && !cited_grounds.is_empty() {
                    format!(
                        "frontmatter declares empty decisions/decisionIds while body cites {} ground IDs ({})",
                        cited_grounds.len(),
                        cited_grounds.iter().cloned().collect::<Vec<_>>().join(", ")
                    )
                } else {
                    "frontmatter duplicates decisions/decisionIds; keep decisions only in the body decision table".to_string()
                };
                findings.push(DesignDocFinding {
                    rule: RULE_DECISION_GROUNDED.to_string(),
                    level: DesignDocLevel::Error,
                    section: None,
                    line: 1,
                    excerpt: "frontmatter: decisions / decisionIds".to_string(),
                    matched: Some("decisionIds".to_string()),
                    message: drift_detail,
                    hint: "remove decisions/decisionIds from YAML frontmatter and keep the body decision table as the single source of truth".to_string(),
                });
            }
        } else {
            findings.push(DesignDocFinding {
                rule: RULE_FRONTMATTER_REQUIRED.to_string(),
                level: DesignDocLevel::Error,
                section: None,
                line: 1,
                excerpt: lines.first().map_or_else(String::new, |l| trim_excerpt(l)),
                matched: None,
                message: "missing YAML frontmatter".to_string(),
                hint: "add YAML frontmatter with schema: design-doc/1, doc_id, kind: design-doc, entity, owner".to_string(),
            });
        }
    }

    // 2. design-doc/chapter-structure (chapter level) + status heading check
    let anchors: BTreeSet<&str> = sections
        .iter()
        .filter_map(|s| s.anchor.as_deref())
        .collect();
    if !options.section_only {
        for required in ["scope", "terms", "open-questions"] {
            if !anchors.contains(required) {
                findings.push(DesignDocFinding {
                    rule: RULE_CHAPTER_STRUCTURE.to_string(),
                    level: DesignDocLevel::Error,
                    section: None,
                    line: body_start_idx + 1,
                    excerpt: format!("missing {{#{required}}}"),
                    matched: Some(format!("#{required}")),
                    message: format!("chapter is missing required section anchor {{#{required}}}"),
                    hint: format!("add a chapter-level section carrying {{#{required}}}"),
                });
            }
        }
    }

    for sec in &sections {
        if is_status_heading_title(&sec.title) {
            findings.push(DesignDocFinding {
                rule: RULE_NO_STATUS_PROSE.to_string(),
                level: DesignDocLevel::Warn,
                section: sec.anchor.clone().or_else(|| Some(sec.title.clone())),
                line: sec.start_line,
                excerpt: trim_excerpt(lines[sec.start_line - 1]),
                matched: Some(sec.title.clone()),
                message: format!(
                    "status heading (`{}`) belongs in canon works/board rather than design docs",
                    sec.title
                ),
                hint: "remove implementation status sections and describe target behavior or intentional product limits".to_string(),
            });
        }
    }

    // Identify `#spec` start line (if present) so we know product vs spec zones.
    let spec_start_line = sections
        .iter()
        .find(|s| s.anchor.as_deref() == Some("spec"))
        .map(|s| s.start_line);

    // 3. Identify feature sections for per-feature-section rules (`required-scenes`).
    let feature_ranges: Vec<(String, usize, usize)> = if options.section_only {
        let label = sections
            .first()
            .and_then(|s| s.anchor.clone())
            .unwrap_or_else(|| "section".to_string());
        vec![(label, body_start_idx + 1, lines.len())]
    } else if let Some(prod) = sections
        .iter()
        .find(|s| s.anchor.as_deref() == Some("product"))
    {
        let end = spec_start_line.map_or(lines.len(), |s| s.saturating_sub(1));
        vec![("product".to_string(), prod.start_line, end)]
    } else {
        sections
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.level == 2
                    && spec_start_line.is_none_or(|sp| s.start_line < sp)
                    && s.anchor
                        .as_deref()
                        .is_some_and(|a| !CHAPTER_META_ANCHORS.contains(&a))
            })
            .map(|(sec_idx, s)| {
                let end = sections[sec_idx + 1..]
                    .iter()
                    .find(|next| next.level <= s.level)
                    .map_or(lines.len(), |next| next.start_line.saturating_sub(1));
                (
                    s.anchor.clone().unwrap_or_else(|| s.title.clone()),
                    s.start_line,
                    end,
                )
            })
            .collect()
    };

    // Check `design-doc/required-scenes` per feature section.
    for (feat_id, start, end) in &feature_ranges {
        let slice_start = start.saturating_sub(1).min(lines.len());
        let slice_end = (*end).min(lines.len());
        let mut combined = String::new();
        for idx in slice_start..slice_end {
            if !fenced[idx] {
                combined.push_str(lines[idx]);
                combined.push('\n');
            }
        }
        let has_na = rx.not_applicable.is_match(&combined);
        let mut missing_scenes = Vec::new();
        if !rx.scene_normal.is_match(&combined) {
            missing_scenes.push("normal");
        }
        if !rx.scene_leave.is_match(&combined) && !has_na {
            missing_scenes.push("leave/cancel");
        }
        if !rx.scene_failure.is_match(&combined) && !has_na {
            missing_scenes.push("failure");
        }
        if !rx.scene_timeout.is_match(&combined) && !has_na {
            missing_scenes.push("timeout/expiry");
        }
        if !missing_scenes.is_empty() {
            findings.push(DesignDocFinding {
                rule: RULE_REQUIRED_SCENES.to_string(),
                level: DesignDocLevel::Error,
                section: Some(feat_id.clone()),
                line: *start,
                excerpt: lines
                    .get(slice_start)
                    .map_or_else(String::new, |l| trim_excerpt(l)),
                matched: Some(missing_scenes.join(", ")),
                message: format!(
                    "feature section `{feat_id}` is missing required scene coverage: {}",
                    missing_scenes.join(", ")
                ),
                hint: "add normal, leave/cancel, failure, and timeout/expiry scenes or an explicit `not-applicable: <reason>` line".to_string(),
            });
        }
    }

    // 4. Parse Markdown tables (decision tables, open-questions tables, and structural status columns)
    let mut parsed_decisions = 0usize;
    let mut ungrounded_decisions = 0usize;
    let mut decision_citations: Vec<(usize, Option<String>, Vec<String>)> = Vec::new();

    let mut idx = body_start_idx;
    while idx < lines.len() {
        if fenced[idx] {
            idx += 1;
            continue;
        }
        let Some(header_cells) = split_table_cells(lines[idx]) else {
            idx += 1;
            continue;
        };
        let Some(sep_cells) = lines.get(idx + 1).and_then(|l| split_table_cells(l)) else {
            idx += 1;
            continue;
        };
        if !is_table_separator(&sep_cells) {
            idx += 1;
            continue;
        }

        let sec = section_at_line(&sections, idx + 1);
        let lower_headers: Vec<String> = header_cells.iter().map(|h| h.to_lowercase()).collect();

        let decision_col = lower_headers.iter().position(|h| {
            h.contains("정한 것")
                || h.contains("결정")
                || h == "decision"
                || h.contains("decision id")
        });
        let ground_col = lower_headers.iter().position(|h| {
            h.contains("근거")
                || h.contains("까닭")
                || h.contains("ground")
                || h.contains("rationale")
                || h.contains("source")
        });
        let is_decision_table = match (decision_col, ground_col) {
            (Some(d), Some(g)) => d != g,
            _ => false,
        };

        let is_open_questions_table =
            sec.as_deref() == Some("open-questions") || sec.as_deref() == Some("open");

        if is_open_questions_table {
            let has_due_col = lower_headers
                .iter()
                .any(|h| h.contains("기한") || h.contains("due") || h.contains("해소"));
            let has_owner_col = lower_headers
                .iter()
                .any(|h| h.contains("담당") || h.contains("답할") || h.contains("owner"));
            if !has_due_col || !has_owner_col {
                findings.push(DesignDocFinding {
                    rule: RULE_NO_UNTRACKED_TBR.to_string(),
                    level: DesignDocLevel::Error,
                    section: sec.clone(),
                    line: idx + 1,
                    excerpt: trim_excerpt(lines[idx]),
                    matched: Some("open-questions".to_string()),
                    message: "open-questions table is missing required owner or due-date column".to_string(),
                    hint: "include ID, content/reason, owner, and due date columns in {#open-questions}".to_string(),
                });
            }
        }

        // Structural status column outside `{#open-questions}`
        if !is_open_questions_table
            && let Some(col_header) = header_cells.iter().find(|h| is_status_column_header(h))
        {
            findings.push(DesignDocFinding {
                    rule: RULE_NO_STATUS_PROSE.to_string(),
                    level: DesignDocLevel::Warn,
                    section: sec,
                    line: idx + 1,
                    excerpt: trim_excerpt(lines[idx]),
                    matched: Some(col_header.clone()),
                    message: format!(
                        "table outside {{#open-questions}} includes a status column (`{col_header}`); track delivery status in canon works/board"
                    ),
                    hint: "remove the status column from this table or move unresolved tracking items into {#open-questions}".to_string(),
                });
        }

        let actor_col = lower_headers
            .iter()
            .position(|h| h.contains("주체") || h.contains("actor") || h.contains("authority"));
        let status_col = lower_headers
            .iter()
            .position(|h| h.contains("상태") || h.contains("status"));
        let supersedes_col = lower_headers
            .iter()
            .position(|h| h.contains("대체") || h.contains("supersedes"));

        let mut row_idx = idx + 2;
        while row_idx < lines.len() && !fenced[row_idx] {
            let Some(cells) = split_table_cells(lines[row_idx]) else {
                break;
            };
            let line_no = row_idx + 1;

            if is_decision_table {
                parsed_decisions += 1;
                let row_sec = section_at_line(&sections, line_no);

                // Extract inline `supersedes` pairs if present.
                if let Some(sup_col) = supersedes_col
                    && let Some(sup_cell) = cells.get(sup_col)
                {
                    let old_ids: Vec<String> = rx
                        .ground_id
                        .find_iter(sup_cell)
                        .filter(|m| !names_a_part(&sup_cell[m.end()..]))
                        .map(|m| m.as_str().to_string())
                        .collect();
                    let row_new_id = cells
                        .first()
                        .and_then(|c| rx.ground_id.find(c))
                        .or_else(|| {
                            ground_col
                                .and_then(|g| cells.get(g))
                                .and_then(|c| rx.ground_id.find(c))
                        })
                        .map(|m| m.as_str().to_string());
                    if let Some(new_id) = row_new_id {
                        for old_id in old_ids {
                            if old_id != new_id {
                                inline_supersedes
                                    .entry(old_id)
                                    .or_insert_with(|| new_id.clone());
                            }
                        }
                    }
                }

                // Flag `open` status duplicated inside decision table.
                if let Some(st_col) = status_col
                    && cells.get(st_col).is_some_and(|s| {
                        s.trim().eq_ignore_ascii_case("open") || s.contains("미결")
                    })
                {
                    findings.push(DesignDocFinding {
                        rule: RULE_DECISION_GROUNDED.to_string(),
                        level: DesignDocLevel::Error,
                        section: row_sec.clone(),
                        line: line_no,
                        excerpt: trim_excerpt(lines[row_idx]),
                        matched: Some("open".to_string()),
                        message: "open decision duplicated inside decision table".to_string(),
                        hint: "move unresolved items to the chapter's {#open-questions} table"
                            .to_string(),
                    });
                }

                // Validate actor column when present (`operator` | `owner` | `other (<owner>)`).
                if let Some(a_col) = actor_col {
                    let val = cells.get(a_col).map_or("", String::as_str).trim();
                    let lower = val.to_lowercase();
                    let ok = lower.contains("operator")
                        || lower.contains("owner")
                        || (lower.starts_with("other") && val.len() > "other".len())
                        || val.contains("오너")
                        || val.contains("담당자");
                    if !ok {
                        findings.push(DesignDocFinding {
                            rule: RULE_DECISION_GROUNDED.to_string(),
                            level: DesignDocLevel::Error,
                            section: row_sec.clone(),
                            line: line_no,
                            excerpt: trim_excerpt(lines[row_idx]),
                            matched: Some(val.to_string()),
                            message: "decision row is missing valid authority actor (`operator`, `owner`, or `other (<owner>)`)".to_string(),
                            hint: "record `operator`, `owner`, or `other (<owner>)` in the actor column".to_string(),
                        });
                    }
                }

                // Validate grounding cell.
                let ground_text = ground_col
                    .and_then(|c| cells.get(c))
                    .map_or("", String::as_str);
                let ids: Vec<String> = rx
                    .ground_id
                    .find_iter(ground_text)
                    .map(|m| m.as_str())
                    .filter(|id| !is_tracking_placeholder_id(id))
                    .map(str::to_string)
                    .collect();
                let has_doc_link = ground_text.contains("](#")
                    || ground_text.contains("](../")
                    || ground_text.contains("](./")
                    || (ground_text.contains("](") && ground_text.contains(".md"));
                if is_ungrounded_marker(ground_text) {
                    ungrounded_decisions += 1;
                    findings.push(DesignDocFinding {
                        rule: RULE_DECISION_GROUNDED.to_string(),
                        level: DesignDocLevel::Info,
                        section: row_sec.clone(),
                        line: line_no,
                        excerpt: trim_excerpt(lines[row_idx]),
                        matched: Some(ground_text.to_string()),
                        message: "decision explicitly marked as ungrounded (awaiting ground ID confirmation)".to_string(),
                        hint: "replace with a ground ID (e.g., ADR-001, org/repo#123, or decision reference) once confirmed".to_string(),
                    });
                } else if ids.is_empty() && !has_doc_link {
                    findings.push(DesignDocFinding {
                        rule: RULE_DECISION_GROUNDED.to_string(),
                        level: DesignDocLevel::Error,
                        section: row_sec.clone(),
                        line: line_no,
                        excerpt: trim_excerpt(lines[row_idx]),
                        matched: Some(ground_text.to_string()),
                        message: "decision row has neither a ground ID nor an explicit `ungrounded` / `근거 번호 없음` marker".to_string(),
                        hint: "cite a ground ID (e.g., ADR-001, org/repo#123, or decision reference) or explicitly mark `ungrounded` / `근거 번호 없음`".to_string(),
                    });
                }

                if !ids.is_empty() {
                    decision_citations.push((line_no, row_sec, ids));
                }
            }

            row_idx += 1;
        }
        idx = row_idx;
    }

    // 5. design-doc/superseded-ground (warn)
    if !inline_supersedes.is_empty() {
        let mut reported: BTreeSet<(usize, String)> = BTreeSet::new();
        for (line_no, sec, ids) in &decision_citations {
            let row_line = lines[*line_no - 1];
            for id in ids {
                if let Some(replacement) = inline_supersedes.get(id) {
                    if row_line.contains(replacement.as_str()) {
                        continue;
                    }
                    if reported.insert((*line_no, id.clone())) {
                        findings.push(DesignDocFinding {
                            rule: RULE_SUPERSEDED_GROUND.to_string(),
                            level: DesignDocLevel::Warn,
                            section: sec.clone(),
                            line: *line_no,
                            excerpt: trim_excerpt(lines[line_no - 1]),
                            matched: Some(id.clone()),
                            message: format!("cited ground `{id}` was superseded by `{replacement}`"),
                            hint: format!("review this decision against `{replacement}` and update the ground ID; when only a part of `{id}` was superseded, write `{id}: <the part>` in the supersedes cell"),
                        });
                    }
                }
            }
        }
        for (idx, line) in lines.iter().enumerate().skip(body_start_idx) {
            if fenced[idx] {
                continue;
            }
            let line_no = idx + 1;
            for m in rx.ground_id.find_iter(line) {
                let id = m.as_str();
                if let Some(replacement) = inline_supersedes.get(id) {
                    if line.contains(replacement.as_str()) {
                        continue;
                    }
                    if reported.insert((line_no, id.to_string())) {
                        findings.push(DesignDocFinding {
                            rule: RULE_SUPERSEDED_GROUND.to_string(),
                            level: DesignDocLevel::Warn,
                            section: section_at_line(&sections, line_no),
                            line: line_no,
                            excerpt: trim_excerpt(line),
                            matched: Some(id.to_string()),
                            message: format!(
                                "cited ground `{id}` was superseded by `{replacement}`"
                            ),
                            hint: format!("update this section to reflect `{replacement}`"),
                        });
                    }
                }
            }
        }
    }

    // 6-9. Line-by-line structural checks across the body.
    let mut in_known_limitations = false;
    let mut in_contracts = false;
    for (idx, line) in lines.iter().enumerate().skip(body_start_idx) {
        if fenced[idx] {
            continue;
        }
        let line_no = idx + 1;
        let trimmed = line.trim();

        if is_known_limitations_line(trimmed) {
            in_known_limitations = true;
            in_contracts = false;
            continue;
        }
        if is_contracts_heading(trimmed) {
            in_contracts = true;
            in_known_limitations = false;
            continue;
        }
        if is_subblock_header(trimmed) {
            in_known_limitations = false;
            in_contracts = false;
        }

        let sec = section_at_line(&sections, line_no);
        let in_spec = spec_start_line.is_some_and(|sp| line_no >= sp);
        let is_quote = trimmed.starts_with('>');

        // 6. design-doc/no-status-prose (warn): structural Markdown task checkboxes `- [ ]` / `- [x]`
        if !is_quote
            && !in_known_limitations
            && let Some(m) = rx.task_checkbox.find(line)
        {
            findings.push(DesignDocFinding {
                    rule: RULE_NO_STATUS_PROSE.to_string(),
                    level: DesignDocLevel::Warn,
                    section: sec.clone(),
                    line: line_no,
                    excerpt: trim_excerpt(line),
                    matched: Some(m.as_str().trim().to_string()),
                    message: "task checklist item (`- [ ]` / `- [x]`) tracks progress; keep delivery checklists in canon works/board instead of design docs".to_string(),
                    hint: "replace task checkboxes with declarative requirements or track tasks in canon".to_string(),
                });
        }

        // 7. design-doc/tech-constraint-dated (warn)
        if !is_quote
            && !in_known_limitations
            && rx.tech_subject.is_match(line)
            && let Some(m) = rx.tech_constraint.find(line)
        {
            let mut lacking = Vec::new();
            if !rx.version_ref.is_match(line) {
                lacking.push("version");
            }
            if !rx.date_ref.is_match(line) {
                lacking.push("YYYY-MM-DD date");
            }
            if !rx.primary_doc_ref.is_match(line) {
                lacking.push("primary doc link");
            }
            if !lacking.is_empty() {
                findings.push(DesignDocFinding {
                        rule: RULE_TECH_CONSTRAINT_DATED.to_string(),
                        level: DesignDocLevel::Warn,
                        section: sec.clone(),
                        line: line_no,
                        excerpt: trim_excerpt(line),
                        matched: Some(m.as_str().to_string()),
                        message: format!(
                            "technology constraint (`{}`) is missing verification metadata: {}",
                            m.as_str(),
                            lacking.join(", ")
                        ),
                        hint: "record the verified stack version, check date (YYYY-MM-DD), and primary documentation link".to_string(),
                    });
            }
        }

        // 8. design-doc/no-untracked-tbr (error)
        if let Some(m) = rx.tbd_word.find(line) {
            findings.push(DesignDocFinding {
                rule: RULE_NO_UNTRACKED_TBR.to_string(),
                level: DesignDocLevel::Error,
                section: sec.clone(),
                line: line_no,
                excerpt: trim_excerpt(line),
                matched: Some(m.as_str().to_string()),
                message: "forbidden `TBD` placeholder".to_string(),
                hint:
                    "replace `TBD` with a tracked `[미결] TBR-NN` entry listed in {#open-questions}"
                        .to_string(),
            });
        }
        for m in rx.tbr_bracket_colon.find_iter(line) {
            findings.push(DesignDocFinding {
                rule: RULE_NO_UNTRACKED_TBR.to_string(),
                level: DesignDocLevel::Error,
                section: sec.clone(),
                line: line_no,
                excerpt: trim_excerpt(line),
                matched: Some(m.as_str().to_string()),
                message: format!(
                    "qualified bracket marker `{}` puts tracking ID inside brackets",
                    m.as_str()
                ),
                hint: "keep the bare marker inside brackets and place the tracking ID immediately after (e.g. `[가정] TBR-01`)".to_string(),
            });
        }
        for m in rx.tbr_bare.find_iter(line) {
            let after = &line[m.end()..];
            if m.as_str() == "TBR"
                && after.starts_with('-')
                && after.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
            {
                continue;
            }
            if !rx.tracking_after.is_match(after) {
                findings.push(DesignDocFinding {
                    rule: RULE_NO_UNTRACKED_TBR.to_string(),
                    level: DesignDocLevel::Error,
                    section: sec.clone(),
                    line: line_no,
                    excerpt: trim_excerpt(line),
                    matched: Some(m.as_str().to_string()),
                    message: format!(
                        "untracked certainty marker `{}` has no linked tracking ID",
                        m.as_str()
                    ),
                    hint: "attach a tracking ID immediately after the marker (e.g. `[가정] TBR-01` or `[미결] ADR-12`) and list it in {#open-questions}".to_string(),
                });
            }
        }

        // 9. design-doc/no-product-code-leak (error) — product layer only (not `#spec`, not `#contracts`)
        if !in_spec && !in_contracts && !is_quote {
            let mut matched_code: Option<String> = None;
            if let Some(c) = rx.code_runner.captures(line).and_then(|c| c.get(1)) {
                matched_code = Some(c.as_str().trim().to_string());
            } else if let Some(c) = rx.code_dir_path.captures(line).and_then(|c| c.get(1)) {
                matched_code = Some(c.as_str().to_string());
            } else if let Some(m) = rx.code_line_ref.find(line) {
                matched_code = Some(m.as_str().to_string());
            } else if let Some(c) = rx.code_ext_file.captures(line).and_then(|c| c.get(1)) {
                matched_code = Some(c.as_str().to_string());
            }
            if let Some(code_hit) = matched_code {
                findings.push(DesignDocFinding {
                    rule: RULE_NO_PRODUCT_CODE_LEAK.to_string(),
                    level: DesignDocLevel::Error,
                    section: sec,
                    line: line_no,
                    excerpt: trim_excerpt(line),
                    matched: Some(code_hit.clone()),
                    message: format!(
                        "implementation path or code invocation (`{code_hit}`) leaked into product design section"
                    ),
                    hint: "describe user/operator behavior in the product section and move file paths or commands to {#contracts} or {#spec}".to_string(),
                });
            }
        }
    }

    findings.sort_by(|a, b| {
        a.line
            .cmp(&b.line)
            .then_with(|| a.level.cmp(&b.level))
            .then_with(|| a.rule.cmp(&b.rule))
    });

    let mut summary = DesignDocSummary {
        feature_sections: feature_ranges.len(),
        parsed_decisions,
        ungrounded_decisions,
        cited_grounds: cited_grounds.into_iter().collect(),
        ..DesignDocSummary::default()
    };
    for f in &findings {
        match f.level {
            DesignDocLevel::Error => summary.errors += 1,
            DesignDocLevel::Warn => summary.warnings += 1,
            DesignDocLevel::Info => summary.infos += 1,
        }
        *summary.by_rule.entry(f.rule.clone()).or_insert(0) += 1;
    }

    DesignDocReport {
        path: path.to_string(),
        summary,
        findings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAN_CHAPTER: &str = r"---
schema: design-doc/1
doc_id: acme-01-login
kind: design-doc
entity: acme/login
owner: auth-owner
---

# 01 Login

## Scope {#scope}

Handles user sign-in and session start. Out of scope: billing.

## Terms {#terms}

- Session: authenticated browser state.

## Sign-in flow {#sign-in}

### Scenes {#sign-in-scenes}

1. Normal: user submits credentials and enters home.
2. Cancel: user cancels sign-in before submission and returns to landing.
3. Failure: wrong password is rejected with an inline error.
4. Timeout: after 15 minutes idle, the challenge expires.

### Decisions {#sign-in-decisions}

| Decision | Reason | Actor | Ground |
| --- | --- | --- | --- |
| Require MFA after login | Security baseline | operator | `ADR-001` |

### Contracts {#sign-in-contracts}

See `contracts/auth.openapi.yaml` for error codes.

## Open questions {#open-questions}

| ID | Question | Reason | Owner | Due |
| --- | --- | --- | --- | --- |
| TBR-01 | Passkey fallback | Needs confirmation | auth-owner | 2027-01-15 |
";

    #[test]
    fn clean_chapter_passes_with_zero_errors_and_warnings() {
        let report = check_design_doc(
            "docs/01-login.md",
            CLEAN_CHAPTER,
            &DesignDocOptions::default(),
        );
        assert_eq!(report.summary.errors, 0, "{report:#?}");
        assert_eq!(report.summary.warnings, 0, "{report:#?}");
        assert_eq!(report.summary.feature_sections, 1);
        assert_eq!(report.summary.parsed_decisions, 1);
        assert_eq!(report.summary.cited_grounds, vec!["ADR-001"]);
    }

    #[test]
    fn detects_structural_status_slots_and_does_not_scan_prose_words() {
        let doc = r"---
schema: design-doc/1
doc_id: acme-01-status
kind: design-doc
entity: acme/status
owner: auth-owner
status: wip
---

## Scope {#scope}
## Terms {#terms}

## Sign-in {#sign-in}

1. Normal: user signs in. Cancel, fail, timeout handled.
This sentence mentions WIP and 구현됨 in prose, which is not scanned by word lists.

### 현재 상태

- [ ] Finish wiring login callback
- [x] Document error codes

| Item | 상태 |
| --- | --- |
| Login | done |

## Open questions {#open-questions}

| ID | Status | Owner | Due |
| --- | --- | --- | --- |
| TBR-01 | open | auth-owner | 2027-01-15 |
";
        let report = check_design_doc("sample.md", doc, &DesignDocOptions::default());
        let status_hits: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.rule == RULE_NO_STATUS_PROSE)
            .collect();
        // 1 frontmatter `status`, 1 heading `현재 상태`, 2 checkboxes, 1 table status column outside `#open-questions`
        assert_eq!(status_hits.len(), 5, "{status_hits:#?}");
    }

    #[test]
    fn respects_bare_marker_followed_by_tracking_id_and_flags_untracked_or_colon() {
        let doc = r"### Sample {#sample}

1. 정상: 시작하면 열린다 [가정] TBR-01.
2. 취소: 취소하면 닫힌다 [미결] RFC-42.
3. 실패: 실패하면 거절한다 [가정].
4. 만료: 만료하면 끝난다 [가정: TBR-02].
";
        let report = check_design_doc(
            "sample.md",
            doc,
            &DesignDocOptions {
                section_only: true,
                ..DesignDocOptions::default()
            },
        );
        let tbr_hits: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.rule == RULE_NO_UNTRACKED_TBR)
            .collect();
        assert_eq!(tbr_hits.len(), 2, "{tbr_hits:#?}");
        assert_eq!(tbr_hits[0].line, 5);
        assert_eq!(tbr_hits[1].line, 6);
    }

    #[test]
    fn superseded_ground_fires_automatically_without_manual_changed_event() {
        let mut opts = DesignDocOptions::default();
        opts.supersedes
            .insert("ADR-001".to_string(), "ADR-002".to_string());
        let report = check_design_doc("docs/01-login.md", CLEAN_CHAPTER, &opts);
        let sup: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.rule == RULE_SUPERSEDED_GROUND)
            .collect();
        assert_eq!(sup.len(), 1, "{sup:#?}");
        assert!(sup[0].message.contains("ADR-002"));
    }

    #[test]
    fn a_ground_superseded_in_one_part_still_stands() {
        let superseded = |cell: &str| {
            let table = format!(
                "| Decision | Reason | Actor | Ground | Supersedes |\n| --- | --- | --- | --- | --- |\n\
                 | Require MFA after login | Security baseline | operator | `ADR-001` | |\n\
                 | Limit tries | Abuse | operator | `ADR-003` | {cell} |\n"
            );
            let start = CLEAN_CHAPTER.find("| Decision |").unwrap();
            let end = CLEAN_CHAPTER.find("### Contracts").unwrap();
            let chapter = [&CLEAN_CHAPTER[..start], &table, "\n", &CLEAN_CHAPTER[end..]].concat();
            let report =
                check_design_doc("docs/01-login.md", &chapter, &DesignDocOptions::default());
            let of_rule = |found: &&DesignDocFinding| found.rule == RULE_SUPERSEDED_GROUND;
            report.findings.iter().filter(of_rule).count()
        };
        for whole in [
            "`ADR-001`",
            "ADR-001",
            "ADR-001 (replaced)",
            "`ADR-001`:",
            "ADR-001: 2026-12-01",
            "ADR-001, ADR-002: the limit",
        ] {
            assert_eq!(superseded(whole), 1, "{whole}");
        }
        for part in [
            "ADR-001: the limit check only",
            "`ADR-001`: 한도 검사만",
            "ADR-002, ADR-001: the limit",
        ] {
            assert_eq!(superseded(part), 0, "{part}");
        }
    }

    #[test]
    fn tech_constraint_requires_version_date_and_primary_doc() {
        let doc = r"### Sample {#sample}

1. 정상: 시작하면 열린다. 취소·실패·만료 처리함.
iOS는 미지원이다.
iOS 18.2 (2026-12-30, https://developer.apple.com/docs/example)에서는 미지원이다.
";
        let report = check_design_doc(
            "sample.md",
            doc,
            &DesignDocOptions {
                section_only: true,
                ..DesignDocOptions::default()
            },
        );
        let tech: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.rule == RULE_TECH_CONSTRAINT_DATED)
            .collect();
        assert_eq!(tech.len(), 1, "{tech:#?}");
        assert_eq!(tech[0].line, 4);
    }

    #[test]
    fn product_code_leak_flags_product_section_and_spares_contracts_and_spec() {
        let doc = r"---
schema: design-doc/1
doc_id: acme-02
kind: design-doc
entity: acme/ops
owner: ops-owner
---

## Scope {#scope}
## Terms {#terms}
## Open questions {#open-questions}

## Ops {#product}
정상·취소·실패·만료 장면.
운영자는 `bun apps/api/main.ts invite`를 실행한다.

**경계와 계약**
계약은 `packages/contract/src/ops.ts`에 있다.

## Spec {#spec}
구현 위치는 `apps/api/auth.root.ts`다.
";
        let report = check_design_doc("docs/02-ops.md", doc, &DesignDocOptions::default());
        let leaks: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.rule == RULE_NO_PRODUCT_CODE_LEAK)
            .collect();
        assert_eq!(leaks.len(), 1, "{leaks:#?}");
        assert_eq!(leaks[0].line, 15);
    }
}
