//! The sections of a scanned brief, the findings collected on them, and the structure rules and waivers.

use canon_gate::lint::Level;
use canon_ingest::brief::{Brief, Frontmatter, Line};

use crate::brief_check::flow::FlowIndex;
use crate::brief_check::{
    default_level, finding_of, is_draft_rule, is_none_answer, Finding, Hit, Levels, Waiver,
    UNATTRIBUTED_RULE,
};
use crate::brief_refs::RefFinding;
use crate::brief_template::{guidance, heading_of, ChangeKind, Role, CHORE_CATEGORIES};
use crate::brief_words;
use crate::brief_words::Words;
use crate::language::Language;

// ───────────────────────────── document scan ─────────────────────────────

/// One section of a brief: its key and role (from its heading), the line of
/// its heading and the lines from the heading to the next section.
pub(crate) struct Section<'a> {
    pub(crate) key: String,
    pub(crate) role: Role,
    pub(crate) marker_line: usize,
    pub(crate) lines: Vec<&'a Line>,
}

impl Section<'_> {
    /// The lines after the section's own heading, blanks dropped.
    pub(crate) fn body(&self) -> Vec<&Line> {
        let mut heading_seen = false;
        self.lines
            .iter()
            .copied()
            .filter(|l| !l.text.trim().is_empty())
            .filter(|l| {
                if !heading_seen && l.text.trim_start().starts_with('#') {
                    heading_seen = true;
                    return false;
                }
                true
            })
            .collect()
    }
}

pub(crate) fn sections(brief: &Brief) -> Vec<Section<'_>> {
    brief
        .sections
        .iter()
        .map(|section| Section {
            key: section.key.to_string(),
            role: section.role,
            marker_line: section.line,
            lines: brief.section_lines(section).iter().collect(),
        })
        .collect()
}

pub(crate) fn excerpt(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 80 {
        format!("{}…", flat.chars().take(80).collect::<String>())
    } else {
        flat
    }
}

/// A step id (`F1`) at the start of `s`, after the markers a list item or
/// heading may carry (`1.`, `-`, `###`, `**`, `[`).
pub(crate) fn leading_flow_id(s: &str) -> Option<String> {
    let mut s = s.trim_start();
    s = s.trim_start_matches('#').trim_start();
    s = s.trim_start_matches(['-', '*']).trim_start();
    let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 && s[digits..].starts_with(['.', ')']) {
        s = s[digits + 1..].trim_start();
    }
    s = s.trim_start_matches(['*', '[']);
    let rest = s.strip_prefix('F')?;
    let n = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if n == 0 || rest[n..].chars().next().is_some_and(char::is_alphanumeric) {
        return None;
    }
    Some(format!("F{}", &rest[..n]))
}

// ───────────────────────────── the rules ─────────────────────────────

pub(crate) struct Out {
    pub(crate) findings: Vec<Finding>,
}

impl Out {
    pub(crate) fn push(
        &mut self,
        rule: &str,
        section: Option<&str>,
        line: usize,
        excerpt: String,
        hint: String,
    ) {
        let (level, fixed) = default_level(rule).expect("every emitted rule is a rule");
        self.findings.push(Finding {
            rule: rule.to_string(),
            level,
            fixed,
            section: section.map(str::to_string),
            line,
            excerpt,
            hint,
            matched: None,
        });
    }

    /// A finding of [`crate::brief_refs`]: at most `warn` for a citation of an approved brief that no longer holds.
    pub(crate) fn push_ref(&mut self, found: RefFinding) {
        self.findings.push(finding_of(found));
    }

    pub(crate) fn push_hit(
        &mut self,
        hit: Hit,
        section: Option<&str>,
        line: usize,
        excerpt: String,
    ) {
        self.push(hit.rule, section, line, excerpt, hit.hint);
        if let Some(finding) = self.findings.last_mut() {
            finding.matched = Some(hit.matched);
        }
    }
}

/// Missing, duplicated and out-of-order sections. A missing section whose
/// heading is nearly there (`## Intnet`, `## intent`) names that heading.
pub(crate) fn structure(
    out: &mut Out,
    secs: &[Section],
    other_h2: &[(usize, String)],
    kind: ChangeKind,
) {
    let expected_sections = kind.sections();
    for expected in expected_sections {
        let found: Vec<&Section> = secs.iter().filter(|s| s.key == expected.key).collect();
        let heading = heading_of(expected.key);
        if found.is_empty() {
            let hint = match canon_ingest::brief::near_miss(heading, other_h2) {
                Some((line, text)) => format!(
                    "`## {text}` on line {line} is not a known heading; rename it `## {heading}`"
                ),
                None => format!("add a `## {heading}` heading and write the section"),
            };
            out.push(
                "brief.section-missing",
                Some(expected.key),
                1,
                format!("no `{}` section", expected.key),
                hint,
            );
        }
        for extra in found.iter().skip(1) {
            out.push(
                "brief.section-duplicate",
                Some(expected.key),
                extra.marker_line,
                format!("second `{heading}` heading"),
                "keep one section per key".to_string(),
            );
        }
    }
    let order = |key: &str| expected_sections.iter().position(|s| s.key == key);
    let known: Vec<(&Section, usize)> = secs
        .iter()
        .filter_map(|s| order(&s.key).map(|o| (s, o)))
        .collect();
    if let Some(pair) = known.windows(2).find(|w| w[1].1 < w[0].1) {
        let section = pair[1].0;
        out.push(
            "brief.section-order",
            Some(&section.key),
            section.marker_line,
            format!("`{}` follows `{}`", section.key, pair[0].0.key),
            format!(
                "sections go in this order: {}",
                expected_sections
                    .iter()
                    .map(|s| s.key)
                    .collect::<Vec<_>>()
                    .join(" → ")
            ),
        );
    }
    if let Some(at) = secs.iter().position(|s| s.key == "materials") {
        for extra in secs[at + 1..].iter().filter(|s| s.key == "materials") {
            out.push(
                "brief.section-duplicate",
                Some("materials"),
                extra.marker_line,
                format!("second `{}` heading", heading_of("materials")),
                "keep one section per key".to_string(),
            );
        }
    }
}

/// The chore rule set's own rules: no flow, detail or acceptance; one
/// valid category; invariants and checks that say something.
pub(crate) fn chore_rules(out: &mut Out, secs: &[Section]) {
    for section in secs
        .iter()
        .filter(|s| ["flow", "detail", "acceptance"].contains(&s.key.as_str()))
    {
        out.push(
            "brief.chore-section",
            Some(&section.key),
            section.marker_line,
            format!("a chore brief has no `{}` section", section.key),
            "a chore adds no flow, detail or acceptance; work that changes behavior is a feature change (`canon changes create` without `--change-kind chore`)".to_string(),
        );
    }
    if let Some(category) = secs.iter().find(|s| s.key == "category") {
        let body = category.body();
        if !body.is_empty() {
            let joined = body
                .iter()
                .map(|l| l.text.trim())
                .collect::<Vec<_>>()
                .join(" ");
            let value = joined
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            if !CHORE_CATEGORIES.contains(&value.as_str()) {
                out.push(
                    "brief.chore-category",
                    Some("category"),
                    body[0].no,
                    excerpt(&joined),
                    format!(
                        "the category is exactly one of: {}",
                        CHORE_CATEGORIES.join(", ")
                    ),
                );
            }
        }
    }
    for key in ["invariants", "checks"] {
        let Some(section) = secs.iter().find(|s| s.key == key) else {
            continue;
        };
        let body = section.body();
        if !body.is_empty() && body.iter().all(|l| is_none_answer(&l.text)) {
            out.push(
                "brief.chore-empty",
                Some(key),
                body[0].no,
                excerpt(&body[0].text),
                format!("a chore states what must not change and how that is checked; `{key}` cannot be \"none\""),
            );
        }
    }
}

/// Empty sections and `TODO`/`TBD`. An empty section is one not yet
/// written; its hint is that section's guidance, in the brief's language.
pub(crate) fn placeholders(out: &mut Out, secs: &[Section], language: &Language) {
    for section in secs {
        let body = section.body();
        if body.is_empty() {
            let key = section.key.as_str();
            out.push(
                "brief.placeholder",
                Some(key),
                section.marker_line,
                "the section is empty".to_string(),
                format!(
                    "write the section; if there is nothing to say, say so in one line. {}",
                    guidance(language, key)
                )
                .trim_end()
                .to_string(),
            );
        }
        for line in body {
            if line
                .text
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w == "TODO" || w == "TBD")
            {
                out.push(
                    "brief.placeholder",
                    Some(&section.key),
                    line.no,
                    excerpt(&line.text),
                    "resolve the TODO/TBD, or move it to the questions section".to_string(),
                );
            }
        }
    }
}

/// What the frontmatter's `touches` leaves unsaid (0.63.1): no value, or, where a delegation keeps something out, no key or
/// paths without a kind.
pub(crate) fn touches_rules(out: &mut Out, brief: &Brief, words: &Words) {
    let front = brief.frontmatter.as_ref();
    match front {
        Some(front) if front.touches_blank => out.push(
            "brief.placeholder",
            None,
            front.touches_line.unwrap_or(1),
            "touches:".to_string(),
            "write what the change touches: `touches: []` for none of `deletion`, `contact`, `hands`, `money`, else a list of those it does".to_string(),
        ),
        _ if !words.any_kept() => {}
        Some(front) if front.touches.is_some() || !front.problems.is_empty() => {
            if brief_words::names_no_kind(brief) {
                out.push(
                    brief_words::NO_KIND_RULE,
                    None,
                    front.touches_line.unwrap_or(1),
                    "`touches` names paths and no kind".to_string(),
                    "a delegation with `untouched` asks what the change does, not only where: add the kinds it has, or a `waive` entry with `rule: brief.no-kind`, `section: brief` and `reason` saying why it has none".to_string(),
                );
            }
        }
        _ => out.push(
            brief_words::TOUCHES_MISSING_RULE,
            None,
            1,
            "no `touches` in the frontmatter".to_string(),
            "say what the change touches: `touches: []` for none of `deletion`, `contact`, `hands`, `money`; a delegation with `untouched` leaves a brief without the key to a person".to_string(),
        ),
    }
}

/// The lines a delegated approval asks about (0.63.1), those of a kind `touches` declares left out.
pub(crate) fn word_rules(out: &mut Out, text: &str, brief: &Brief, words: &Words) {
    let declared = brief
        .frontmatter
        .as_ref()
        .and_then(|front| front.touches.as_deref())
        .unwrap_or_default();
    for line in brief_words::asked(text, brief, words) {
        if declared.contains(&line.touch) {
            continue;
        }
        let rule = brief_words::rule_of(line.touch);
        let kind = line.touch.as_str();
        let section = line.section;
        out.push(
            rule,
            (section != brief_words::WHOLE_BRIEF).then_some(section),
            line.line,
            line.text,
            format!("a delegation that keeps {kind} out asks for an answer to this line: add `{kind}` to `touches` when the change does that, else a `waive` entry with `rule: {rule}`, `section: {section}`, `match: \"<text of the line>\"` and `reason`"),
        );
    }
}

/// Flow-step rules and the detail-to-flow match. Returns the flow ids
/// (first occurrences, in order) with the line each is on.
pub(crate) fn flow_and_detail(out: &mut Out, secs: &[Section]) -> Vec<(String, usize)> {
    let Some(flow) = secs.iter().find(|s| s.key == "flow") else {
        return Vec::new();
    };
    let flow_body = flow.body();
    let mut ids: Vec<(String, usize)> = Vec::new();
    for line in &flow_body {
        if line.text.trim_start().starts_with('<') {
            continue;
        }
        if let Some(id) = leading_flow_id(&line.text) {
            if ids.iter().any(|(seen, _)| *seen == id) {
                out.push(
                    "brief.flow-duplicate-id",
                    Some("flow"),
                    line.no,
                    excerpt(&line.text),
                    format!("`{id}` is already a step; ids are stable and unique"),
                );
            } else {
                ids.push((id, line.no));
            }
        }
    }
    if ids.is_empty() && !flow_body.is_empty() {
        out.push(
            "brief.flow-no-steps",
            Some("flow"),
            flow_body[0].no,
            excerpt(&flow_body[0].text),
            format!("write the flow as a numbered list whose items start with `F1`, `F2`, …: `1. F1 …` (under `## {}`)", heading_of("flow")),
        );
    }
    let Some(detail) = secs.iter().find(|s| s.key == "detail") else {
        return ids;
    };
    let detail_body = detail.body();
    let headings: Vec<(String, usize)> = detail_body
        .iter()
        .filter(|l| l.text.trim_start().starts_with("###"))
        .map(|l| {
            (
                leading_flow_id(&l.text).unwrap_or_else(|| "?".to_string()),
                l.no,
            )
        })
        .collect();
    if !ids.is_empty() && !detail_body.is_empty() {
        let expected: Vec<&str> = ids.iter().map(|(id, _)| id.as_str()).collect();
        let actual: Vec<&str> = headings.iter().map(|(id, _)| id.as_str()).collect();
        if expected != actual {
            let at = (0..headings.len())
                .find(|&i| expected.get(i) != Some(&actual[i]))
                .and_then(|i| headings.get(i))
                .map_or(detail.marker_line, |h| h.1);
            out.push(
                "brief.detail-mismatch",
                Some("detail"),
                at,
                format!(
                    "detail headings: {}",
                    if actual.is_empty() {
                        "none".to_string()
                    } else {
                        actual.join(", ")
                    }
                ),
                format!(
                    "one `### <F-id> …` subheading per flow step, in order: {}",
                    expected.join(", ")
                ),
            );
        }
    }
    ids
}

/// A step no scenario points at, and a step with no failure scenario.
pub(crate) fn coverage(
    out: &mut Out,
    secs: &[Section],
    ids: &[(String, usize)],
    index: &FlowIndex,
) {
    if !secs.iter().any(|s| s.key == "flow") {
        return;
    }
    for (id, line) in ids {
        match index.get(id) {
            None => out.push(
                "brief.flow-uncovered",
                Some("flow"),
                *line,
                id.clone(),
                format!("no scenario is tagged `@flow:<change>.{id}`; add one with `canon scenarios create --flow {id}`"),
            ),
            Some(scenarios) if !scenarios.iter().any(|s| s.failure) => out.push(
                "brief.flow-no-failure",
                Some("flow"),
                *line,
                id.clone(),
                format!("{} scenario(s) cover {id}, none is `@case:failure`; add the failure path", scenarios.len()),
            ),
            Some(_) => {}
        }
    }
}

/// `findings` less those a `waive` entry clears, with what is wrong in the frontmatter added, and the entries. They have
/// their levels already, so a rule at `off` leaves its waiver nothing to match.
pub(crate) fn apply_waivers(
    findings: Vec<Finding>,
    frontmatter: Option<&Frontmatter>,
    draft: bool,
    levels: Levels<'_>,
) -> (Vec<Finding>, Vec<Waiver>) {
    let mut kept = findings;
    let mut waivers = Vec::new();
    let mut invalid = Vec::new();
    for (line, message) in frontmatter.iter().flat_map(|f| f.problems.iter()) {
        invalid.push(Finding {
            rule: "brief.frontmatter-invalid".to_string(),
            level: Level::Error,
            fixed: true,
            section: None,
            line: *line,
            excerpt: excerpt(message),
            matched: None,
            hint: "the frontmatter is YAML with the keys `kind` (`chore`), `waive` (a list of `rule`, `section`, `reason`, optionally `match`), `touches` (a list of `deletion`, `contact`, `hands`, `money`; `[]` for none), `modules` (a list of module names) and `imports` (a list of `<repo>@<sha>:<path>`, or `{ none: \"<reason>\" }`); fix it, and no waiver is read until it parses"
                .to_string(),
        });
    }
    for entry in frontmatter.iter().flat_map(|f| f.waivers.iter()) {
        let rule = entry.rule.as_deref().map(str::trim).and_then(|rule| {
            let level = levels.of(rule)?;
            let refused =
                rule == UNATTRIBUTED_RULE || (draft && is_draft_rule(rule) && level.blocks());
            (!refused).then_some((rule, level))
        });
        let section = entry
            .section
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let reason = entry
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty());
        let needle_ok = match &entry.match_text {
            Some(text) => !text.trim().is_empty(),
            None => !rule.is_some_and(|(rule, _)| brief_words::needs_match(rule)),
        };
        match (rule, section, reason) {
            (Some((rule, level)), Some(section), Some(reason)) if needle_ok && entry.unknown_keys.is_empty() && entry.not_text.is_empty() => {
                let match_text = entry.match_text.clone();
                let before = kept.len();
                kept.retain(|f| {
                    let hit = f.rule == rule && f.section.as_deref().unwrap_or("brief") == section && match_text.as_ref().is_none_or(|n| f.matched.as_deref().is_some_and(|m| m.contains(n.as_str())) || f.excerpt.contains(n.as_str()));
                    !hit
                });
                waivers.push(Waiver { level, applied: kept.len() < before, rule: rule.to_string(), section: section.to_string(), reason: reason.to_string(), line: entry.line, match_text });
            }
            _ => invalid.push(Finding {
                rule: "brief.waiver-invalid".to_string(),
                level: Level::Error,
            fixed: true,
                section: None,
                line: entry.line,
                excerpt: excerpt(&format!(
                    "rule {} section {}{}",
                    entry.rule.as_deref().unwrap_or("(none)"),
                    entry.section.as_deref().unwrap_or("(none)"),
                    if entry.reason.as_deref().is_none_or(|r| r.trim().is_empty()) { ", no reason" } else { "" }
                )),
                matched: None,
                hint: "write each `waive` entry with `rule: <rule-id>` (a known id), `section: <section key or brief>` and `reason: \"<why>\"` that is not empty, and optionally `match: \"<text>\"`, which `brief.deletion-word` and `brief.contact-word` require; no other key".to_string(),
            }),
        }
    }
    kept.extend(invalid);
    kept.sort_by_key(|f| f.line);
    (kept, waivers)
}
