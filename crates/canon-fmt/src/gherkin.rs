//! A minimal, line-based `.feature` file scan — never a real Gherkin
//! parser (the donor's own parsing engine, `gherkin-official`, stays
//! authoritative for `parity.py`; canon only needs enough structure to
//! find `Feature:`/`Scenario:` headers, their immediately-following
//! `# canon: {...}` provenance comment if present, and each scenario's
//! leading `@<area>.<surface>.<nn>`-shaped tag for partition-value
//! cross-checking). s15 P3a (task 3.2) extends the scan ADDITIVELY —
//! `headers`/`scenario_ids` are unchanged, so `check.rs`'s existing
//! `resolve::resolve_feature(&scan.scenario_ids)` caller keeps working
//! untouched — to also SURFACE what the line-scan already reads: each
//! scenario tag paired with the `Scenario:`/`Scenario Outline:` header
//! immediately following it, exposing that header's label as the
//! scenario's `title` (design D4). This is retention of information
//! the scan already walks past, never a new parser.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::family::feature::FeatureProvenance;
use canon_model::ids::SpecDigest;

/// A parsed and normalized `@formal(<path>#<property>)` scenario tag binding a
/// Gherkin scenario to a property or theorem in a formal model file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FormalTag {
    /// Normalized repository-relative `/`-separated model path.
    pub path: String,
    /// Property or theorem identifier inside the model.
    pub property: String,
}

/// Why a `@formal(...)` tag could not be parsed or normalized.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormalTagError {
    /// Missing `@formal(...)` wrapper.
    #[error("formal tag `{0}` must use `@formal(<path>#<property>)`")]
    Syntax(String),
    /// Missing `#` separator or multiple `#` characters.
    #[error("formal tag `{0}` must separate model path and property with a single `#`")]
    MissingPropertySeparator(String),
    /// Model path is empty, absolute, contains `..`, ends with `/`, or carries control characters.
    #[error("formal tag `{0}` has an invalid repository-relative model path")]
    InvalidPath(String),
    /// Property name is empty or contains whitespace or control characters.
    #[error("formal tag `{0}` has an invalid property name")]
    InvalidProperty(String),
}

impl FormalTag {
    /// Parse and normalize a `@formal(<path>#<property>)` tag (with or without the leading `@`).
    pub fn parse(raw: &str) -> Result<Self, FormalTagError> {
        let stripped = raw.strip_prefix('@').unwrap_or(raw);
        let Some(inner) = stripped
            .strip_prefix("formal(")
            .and_then(|rest| rest.strip_suffix(')'))
        else {
            return Err(FormalTagError::Syntax(raw.to_string()));
        };
        Self::parse_inner(inner, raw)
    }

    /// Parse and normalize the `<path>#<property>` payload inside `@formal(...)`.
    pub fn parse_value(inner: &str) -> Result<Self, FormalTagError> {
        Self::parse_inner(inner, &format!("@formal({inner})"))
    }

    fn parse_inner(inner: &str, display: &str) -> Result<Self, FormalTagError> {
        let Some((raw_path, raw_property)) = inner.split_once('#') else {
            return Err(FormalTagError::MissingPropertySeparator(
                display.to_string(),
            ));
        };
        if raw_property.contains('#') {
            return Err(FormalTagError::MissingPropertySeparator(
                display.to_string(),
            ));
        }
        let path = normalize_formal_path(raw_path)
            .ok_or_else(|| FormalTagError::InvalidPath(display.to_string()))?;
        if raw_property.is_empty()
            || raw_property
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(FormalTagError::InvalidProperty(display.to_string()));
        }
        Ok(Self {
            path,
            property: raw_property.to_string(),
        })
    }

    /// Canonical tag form `@formal(<normalized-path>#<property>)`.
    pub fn canonical(&self) -> String {
        format!("@formal({}#{})", self.path, self.property)
    }
}

/// Normalize a repository-relative formal model path (`/`-separated, no leading `./`,
/// no duplicate slashes, no absolute or `..` segments, no whitespace/control chars).
pub fn normalize_formal_path(raw: &str) -> Option<String> {
    if raw.is_empty()
        || raw.ends_with('/')
        || raw.ends_with('\\')
        || raw.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return None;
    }
    let replaced = raw.replace('\\', "/");
    if replaced.starts_with('/') {
        return None;
    }
    let mut segments: Vec<&str> = Vec::new();
    for segment in replaced.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return None;
        }
        // Reject Windows drive prefixes such as `C:`.
        if segments.is_empty() && segment.contains(':') {
            return None;
        }
        segments.push(segment);
    }
    if segments.is_empty() {
        return None;
    }
    Some(segments.join("/"))
}

/// Parse and normalize every valid `@formal(<path>#<property>)` tag on each scenario in `text`,
/// deduplicated and sorted per scenario id.
pub fn formal_tags_of(text: &str) -> BTreeMap<String, Vec<FormalTag>> {
    let scanned = scan(text);
    let mut by_scenario: BTreeMap<String, BTreeSet<FormalTag>> = BTreeMap::new();
    for scenario in scanned.scenarios {
        for raw in &scenario.formal_tags {
            if let Ok(tag) = FormalTag::parse_value(raw) {
                by_scenario
                    .entry(scenario.scenario_id.clone())
                    .or_default()
                    .insert(tag);
            }
        }
    }
    by_scenario
        .into_iter()
        .map(|(id, tags)| (id, tags.into_iter().collect()))
        .collect()
}

/// One `Feature:` or `Scenario:` header's provenance-comment state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderScan {
    pub line_no: usize,
    pub label: String,
    pub has_provenance: bool,
}

/// One `@<area>.<surface>.<nn>`-shaped tag paired with the header
/// label of the `Scenario:`/`Scenario Outline:` it immediately
/// precedes (design D4/task 3.2) — `canon inventory sync`'s `title`
/// source. A tag with no following scenario header (e.g. the last line
/// of a malformed file) never appears here — [`FeatureScan::
/// scenario_ids`] still collects it for `resolve_feature`'s area check,
/// but a titled index record can only be minted for a tag the scan
/// could actually pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioScan {
    pub scenario_id: String,
    pub title: String,
    /// Raw `@subject:<value>` tag values (the substring after
    /// `subject:`), retained exactly as authored for inventory sync's
    /// fail-soft grammar/duplicate diagnostic.
    pub subject_tags: Vec<String>,
    /// Raw `@lane:<value>` tag values, retained exactly as authored for
    /// inventory sync's fail-soft grammar/duplicate diagnostic.
    pub lane_tags: Vec<String>,
    /// Raw `@case:<value>` tag values (which path of the behavior the
    /// scenario specifies — e.g. `happy`, `failure`, `edge`), retained
    /// exactly as authored for inventory sync's fail-soft diagnostic.
    pub case_tags: Vec<String>,
    /// Raw `@proof:<value>` tag values (0.56: `package`, `stack` or `live`), retained exactly as
    /// authored for inventory sync's fail-soft diagnostic.
    pub proof_tags: Vec<String>,
    /// Raw `@flow:<change>.<F-id>` tag values (0.19 D4): the brief flow
    /// step(s) the scenario covers, retained as authored.
    pub flow_tags: Vec<String>,
    /// Raw `@formal(<path>#<property>)` tag payloads (the substring inside
    /// `formal(...)`), retained as authored; use [`Self::parsed_formal_tags`]
    /// to validate and normalize them.
    pub formal_tags: Vec<String>,
    /// Namespaces from `@name:value`-shaped tags other than the
    /// recognized `subject`, `lane`, `case`, and `flow` axes. Plain tags are
    /// ignored.
    pub unknown_namespace_tags: Vec<String>,
}

impl ScenarioScan {
    /// Parse and normalize every `@formal(...)` tag paired with this scenario.
    pub fn parsed_formal_tags(&self) -> Vec<Result<FormalTag, FormalTagError>> {
        self.formal_tags
            .iter()
            .map(|raw| FormalTag::parse_value(raw))
            .collect()
    }
}

#[derive(Debug, Clone, Default)]
pub struct FeatureScan {
    pub headers: Vec<HeaderScan>,
    pub scenario_ids: Vec<String>,
    /// Only scenario-id tags that pair with a following Scenario header
    /// carry a titled scan entry.
    pub scenarios: Vec<ScenarioScan>,
    /// The `at` of the `# canon: {...}` provenance line that belongs to each scenario header (the nearest one
    /// in the comment block above its tags, else the first line after the header), by scenario id: when
    /// `canon scenarios create` wrote it (0.42). A scenario with no readable provenance time has no entry.
    pub created_at: BTreeMap<String, chrono::DateTime<chrono::Utc>>,
}

impl FeatureScan {
    pub fn missing_provenance_count(&self) -> usize {
        self.headers.iter().filter(|h| !h.has_provenance).count()
    }
}

/// Scan `text` (a `.feature` file's full content).
pub fn scan(text: &str) -> FeatureScan {
    let lines: Vec<&str> = text.lines().collect();
    let mut result = FeatureScan::default();
    // Scenario tags seen since the last header was consumed — paired
    // with the NEXT `Scenario:`/`Scenario Outline:` header (design D4).
    // A `Feature:` header (or any other non-scenario header) clears
    // this without pairing, so a stray pre-`Feature:` tag never links
    // to a scenario several blocks later.
    let mut pending_scenario_ids: Vec<String> = Vec::new();
    // Axis and unknown namespace tags travel with the same pending
    // scenario block as the scenario id.
    let mut pending_subject_tags: Vec<String> = Vec::new();
    let mut pending_lane_tags: Vec<String> = Vec::new();
    let mut pending_case_tags: Vec<String> = Vec::new();
    let mut pending_proof_tags: Vec<String> = Vec::new();
    let mut pending_flow_tags: Vec<String> = Vec::new();
    let mut pending_formal_tags: Vec<String> = Vec::new();
    let mut pending_unknown_namespace_tags: Vec<String> = Vec::new();
    // The line index of the provenance comment the PREVIOUS header
    // claimed in the trailing position. One comment serves one header:
    // a `Feature:`'s own trailing comment must not double as the
    // leading comment of a scenario written directly beneath it with
    // no blank line between.
    let mut claimed_trailing: Option<usize> = None;

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if let Some(label) = header_label(trimmed) {
            // Trailing form: the first non-blank line after the header.
            // Leading form: any provenance comment in the contiguous
            // `@`/`#` block directly above the header, excluding a line
            // the previous header already claimed.
            let trailing_provenance = lines[i + 1..]
                .iter()
                .position(|l| !l.trim().is_empty())
                .map(|offset| i + 1 + offset)
                .filter(|&j| FeatureProvenance::parse_comment_line(lines[j]).is_some());
            let mut leading_provenance = false;
            let mut leading_at: Option<chrono::DateTime<chrono::Utc>> = None;
            for j in (0..i).rev() {
                if Some(j) == claimed_trailing {
                    break;
                }
                let above = lines[j].trim_start();
                if above.is_empty() || !(above.starts_with('@') || above.starts_with('#')) {
                    break;
                }
                if let Some(provenance) = FeatureProvenance::parse_comment_line(above) {
                    leading_provenance = true;
                    leading_at.get_or_insert(provenance.at);
                }
            }
            let trailing_at = trailing_provenance
                .and_then(|j| FeatureProvenance::parse_comment_line(lines[j]))
                .map(|p| p.at);
            let header_at = leading_at.or(trailing_at);
            let has_provenance = trailing_provenance.is_some() || leading_provenance;
            claimed_trailing = trailing_provenance;
            result.headers.push(HeaderScan {
                line_no: i + 1,
                label: label.clone(),
                has_provenance,
            });
            if is_scenario_header(trimmed) {
                for scenario_id in pending_scenario_ids.drain(..) {
                    if let Some(at) = header_at {
                        result.created_at.insert(scenario_id.clone(), at);
                    }
                    result.scenarios.push(ScenarioScan {
                        scenario_id,
                        title: label.clone(),
                        subject_tags: pending_subject_tags.clone(),
                        lane_tags: pending_lane_tags.clone(),
                        case_tags: pending_case_tags.clone(),
                        proof_tags: pending_proof_tags.clone(),
                        flow_tags: pending_flow_tags.clone(),
                        formal_tags: pending_formal_tags.clone(),
                        unknown_namespace_tags: pending_unknown_namespace_tags.clone(),
                    });
                }
                pending_subject_tags.clear();
                pending_lane_tags.clear();
                pending_case_tags.clear();
                pending_proof_tags.clear();
                pending_flow_tags.clear();
                pending_formal_tags.clear();
                pending_unknown_namespace_tags.clear();
            } else {
                pending_scenario_ids.clear();
                pending_subject_tags.clear();
                pending_lane_tags.clear();
                pending_case_tags.clear();
                pending_proof_tags.clear();
                pending_flow_tags.clear();
                pending_formal_tags.clear();
                pending_unknown_namespace_tags.clear();
            }
        }
        for tag in trimmed.split_whitespace().filter(|t| t.starts_with('@')) {
            let candidate = &tag[1..];
            if let Some(subject) = candidate.strip_prefix("subject:") {
                pending_subject_tags.push(subject.to_string());
            } else if let Some(lane) = candidate.strip_prefix("lane:") {
                pending_lane_tags.push(lane.to_string());
            } else if let Some(case) = candidate.strip_prefix("case:") {
                pending_case_tags.push(case.to_string());
            } else if let Some(proof) = candidate.strip_prefix("proof:") {
                pending_proof_tags.push(proof.to_string());
            } else if let Some(flow) = candidate.strip_prefix("flow:") {
                pending_flow_tags.push(flow.to_string());
            } else if let Some(formal) = candidate
                .strip_prefix("formal(")
                .and_then(|rest| rest.strip_suffix(')'))
            {
                pending_formal_tags.push(formal.to_string());
            } else if candidate.starts_with("formal(") {
                pending_unknown_namespace_tags.push("formal".to_string());
            } else if let Some((namespace, _value)) = candidate.split_once(':') {
                if !namespace.is_empty()
                    && namespace.as_bytes()[0].is_ascii_lowercase()
                    && namespace
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                {
                    pending_unknown_namespace_tags.push(namespace.to_string());
                }
            } else if looks_like_scenario_id(candidate) {
                result.scenario_ids.push(candidate.to_string());
                pending_scenario_ids.push(candidate.to_string());
            }
        }
    }
    result
}

fn header_label(trimmed: &str) -> Option<String> {
    for prefix in ["Feature:", "Scenario:", "Scenario Outline:"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return Some(rest.trim().to_string());
        }
    }
    None
}

/// Whether `trimmed` is a `Scenario:`/`Scenario Outline:` header
/// specifically — as opposed to `Feature:` — the ONLY kind a pending
/// scenario tag pairs with (design D4).
fn is_scenario_header(trimmed: &str) -> bool {
    trimmed.starts_with("Scenario:") || trimmed.starts_with("Scenario Outline:")
}

/// `<area>.<surface>.<nn>` — mirrors `canon_model::ids`'s
/// `is_scenario_id` grammar loosely (this module intentionally doesn't
/// depend on `ScenarioId::parse` failing softly; a tag that doesn't
/// look like an id is just not collected, never an error).
pub(crate) fn looks_like_scenario_id(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 3
        && parts.iter().take(2).all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
        && parts[2].len() >= 2
        && parts[2].chars().all(|c| c.is_ascii_digit())
}

/// sha256-hex over a `.feature` file's raw bytes (design D4) — a thin,
/// gherkin-scoped wrapper over `SpecDigest::of` so `canon inventory
/// sync` has one import for "the digest a scanned `.feature` file's
/// `Scenario.source_digest` freshness signal is derived from". NOT a
/// digest over anything the line-scan interprets — the file's exact
/// byte content, so any edit (including one the scan can't see through,
/// e.g. a body step) changes it (design R8: file-granularity churn is
/// accepted). A review pins [`scenario_digests`] instead (0.15 D1).
pub fn source_digest(bytes: &[u8]) -> SpecDigest {
    SpecDigest::of(bytes)
}

/// Version tag at the head of every [`scenario_digests`] input, so a
/// change to what the digest covers can never collide with the old one.
const SCENARIO_DIGEST_FORMAT: &str = "canon-scenario-digest/1";

/// What one scenario means, as `Scenario.scenario_digest` (0.15 D1): a
/// sha256 per scenario-id tag in `text`, over a canonical rendering of
/// exactly what gives that scenario its meaning and nothing else:
///
/// 1. the Feature's tags (Gherkin scenarios inherit them);
/// 2. the Feature-level `Background:` block, when there is one;
/// 3. the enclosing `Rule:` header line and its tags, and that Rule's
///    own `Background:` block, when the scenario is inside one;
/// 4. the scenario's own tags and its block: the
///    `Scenario:`/`Scenario Outline:`/`Example:` header, description,
///    steps, doc strings, data tables and `Examples:` (with their tags).
///
/// Canonical rendering, so that layout never counts and values always do:
/// - header, description and step lines are trimmed at both ends; blank
///   lines and `#` comment lines (including the `# canon:` provenance
///   comments) are dropped;
/// - the tags in front of one header (over any number of lines, up to a
///   `#` comment on the line) are one set: sorted, de-duplicated, single
///   spaces, so reordering or re-wrapping tags never counts;
/// - a table row (`| a | b |`) is its cells, each trimmed and unescaped as
///   Gherkin does (`\|`, `\\`, `\n`), written length-prefixed, so
///   re-aligning a table never counts and any cell value change does;
/// - a doc string (`"""` or ```` ``` ````) keeps its delimiters trimmed
///   (with any media type) and each content line dedented by the opening
///   delimiter's indentation, as Gherkin does, with escaped delimiters
///   unescaped. The remaining whitespace, including indentation inside the
///   doc string and trailing spaces, counts.
///
/// The Feature's own header and description, other scenarios, and other
/// Rules never count: appending, removing or editing a sibling scenario
/// leaves this digest alone, and editing a Background moves the digest of
/// every scenario that inherits it. Every scenario-id tag on one scenario
/// gets that scenario's digest.
pub fn scenario_digests(text: &str) -> BTreeMap<String, SpecDigest> {
    walk_scenarios(text).digests
}

/// Version tag at the head of every steps digest's input.
const STEPS_DIGEST_FORMAT: &str = "canon-steps-digest/1";

/// The two digests of every scenario-id tag in a `.feature` file, from one walk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeatureDigests {
    /// [`scenario_digests`]: what a review pins.
    pub scenarios: BTreeMap<String, SpecDigest>,
    /// What a test of the scenario runs, as `Scenario.steps_digest` (0.68), which evidence records: a sha256 over the steps of
    /// the inherited Backgrounds and of the scenario, their tables and doc strings, and the rows of its `Examples:`, rendered
    /// as [`scenario_digests`] renders them, with one space after a step's keyword. Titles, descriptions, tags, comments and
    /// the names of blocks never count.
    pub steps: BTreeMap<String, SpecDigest>,
}

/// [`FeatureDigests`] of `text`.
pub fn feature_digests(text: &str) -> FeatureDigests {
    let walk = walk_scenarios(text);
    FeatureDigests {
        scenarios: walk.digests,
        steps: walk.steps,
    }
}

/// What one scenario says, as search reads it (0.31): its title and the text of exactly what
/// [`scenario_digests`] covers: the inherited Feature tags and Background, the Rule header and
/// Background, and the scenario's own tags, header, steps, doc strings, table rows and `Examples:`.
/// One line per element; a table row is its cells joined by ` | `.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioBody {
    /// The `Scenario:` header's label.
    pub title: String,
    pub text: String,
}

/// The [`ScenarioBody`] of every scenario-id tag in `text`: the walk [`scenario_digests`] makes, so what a
/// body holds and what a digest covers cannot drift apart.
pub fn scenario_bodies(text: &str) -> BTreeMap<String, ScenarioBody> {
    walk_scenarios(text).bodies
}

/// The walk behind [`scenario_digests`] and [`scenario_bodies`].
fn walk_scenarios(text: &str) -> DigestWalk {
    let mut walk = DigestWalk::default();
    // An open doc string: its delimiter and the opening line's indentation.
    let mut doc_string: Option<(&str, usize)> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if let Some((delimiter, indent)) = doc_string {
            if line.starts_with(delimiter) {
                doc_string = None;
                walk.argument(line);
            } else {
                walk.argument(&doc_string_line(raw, delimiter, indent));
            }
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('@') {
            walk.pending_tags.extend(
                line.split_whitespace()
                    .take_while(|t| !t.starts_with('#'))
                    .filter(|t| t.starts_with('@'))
                    .map(str::to_string),
            );
            continue;
        }
        match [
            "Feature:",
            "Rule:",
            "Background:",
            "Scenario Outline:",
            "Scenario Template:",
            "Scenario:",
            "Example:",
        ]
        .into_iter()
        .find(|k| line.starts_with(k))
        {
            Some("Feature:") => walk.feature(),
            Some("Rule:") => walk.rule(line),
            Some("Background:") => walk.background(line),
            Some(_) => walk.scenario(line),
            None => {
                // Tags above a non-header line (an `Examples:` table)
                // belong to the block they sit in.
                if let Some(tags) = walk.take_tags() {
                    walk.content(&tags);
                }
                if line.starts_with('|') {
                    let row = table_row(line);
                    walk.content(&row);
                    walk.tested(row);
                    continue;
                }
                for delimiter in ["\"\"\"", "```"] {
                    if line.starts_with(delimiter) {
                        doc_string = Some((
                            delimiter,
                            raw.chars().take_while(|c| c.is_whitespace()).count(),
                        ));
                    }
                }
                if doc_string.is_some() {
                    walk.argument(line);
                    continue;
                }
                walk.content(line);
                if let Some((keyword, sentence)) = step_line(line) {
                    walk.tested(format!("{keyword} {sentence}"));
                } else if line.starts_with("Examples:") || line.starts_with("Scenarios:") {
                    walk.tested("Examples".to_string());
                }
            }
        }
    }
    walk.close();
    walk
}

/// The keyword and the sentence of a step line.
fn step_line(line: &str) -> Option<(&str, &str)> {
    let (keyword, sentence) = line.split_once(char::is_whitespace)?;
    ["Given", "When", "Then", "And", "But", "*"]
        .contains(&keyword)
        .then(|| (keyword, sentence.trim_start()))
}

/// One doc string content line as Gherkin reads it: up to `indent`
/// leading whitespace characters removed (the opening delimiter's
/// indentation), an escaped delimiter unescaped, everything else kept.
fn doc_string_line(raw: &str, delimiter: &str, indent: usize) -> String {
    let leading = raw
        .chars()
        .take(indent)
        .take_while(|c| c.is_whitespace())
        .map(char::len_utf8)
        .sum::<usize>();
    let escaped: String = delimiter.chars().flat_map(|c| ['\\', c]).collect();
    raw[leading..].replace(&escaped, delimiter)
}

/// A table row's canonical form: `|` then each cell, trimmed and
/// unescaped (`\|` → `|`, `\\` → `\`, `\n` → newline; any other escape
/// kept as written), as `<byte length>:<cell>`. Text after the last `|`
/// is not a cell.
fn table_row(line: &str) -> String {
    let mut cells: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut chars = line.trim().chars().skip(1);
    while let Some(c) = chars.next() {
        match c {
            '|' => cells.push(std::mem::take(&mut cell)),
            '\\' => match chars.next() {
                Some('|') => cell.push('|'),
                Some('\\') => cell.push('\\'),
                Some('n') => cell.push('\n'),
                Some(other) => {
                    cell.push('\\');
                    cell.push(other);
                }
                None => cell.push('\\'),
            },
            other => cell.push(other),
        }
    }
    let mut row = String::from("|");
    for cell in cells {
        let cell = cell.trim();
        row.push_str(&format!("{}:{cell}", cell.len()));
    }
    row
}

/// Which block a content line belongs to in [`scenario_digests`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Block {
    /// The Feature's or a Rule's header and description: no scenario's
    /// meaning, dropped.
    #[default]
    Description,
    FeatureBackground,
    RuleBackground,
    Scenario,
}

/// [`scenario_digests`]'s state: the inherited context and the open
/// scenario.
#[derive(Default)]
struct DigestWalk {
    /// The tags seen since the last header, as a set.
    pending_tags: std::collections::BTreeSet<String>,
    feature_tags: Vec<String>,
    feature_background: Vec<String>,
    /// The enclosing Rule's tags and header; empty outside a Rule.
    rule: Vec<String>,
    rule_background: Vec<String>,
    /// The open scenario's scenario-id tags and canonical lines.
    scenario_ids: Vec<String>,
    scenario_lines: Vec<String>,
    /// What a test runs ([`FeatureDigests::steps`]), of each block `scenario_lines` and its like hold.
    feature_background_steps: Vec<String>,
    rule_background_steps: Vec<String>,
    scenario_steps: Vec<String>,
    block: Block,
    digests: BTreeMap<String, SpecDigest>,
    steps: BTreeMap<String, SpecDigest>,
    bodies: BTreeMap<String, ScenarioBody>,
}

impl DigestWalk {
    /// The pending tags as one canonical line (sorted, single-spaced), or
    /// `None` when there are none.
    fn take_tags(&mut self) -> Option<String> {
        let tags = std::mem::take(&mut self.pending_tags);
        (!tags.is_empty()).then(|| tags.into_iter().collect::<Vec<_>>().join(" "))
    }

    fn feature(&mut self) {
        self.close();
        self.feature_tags = self.take_tags().into_iter().collect();
        self.feature_background.clear();
        self.feature_background_steps.clear();
        self.rule.clear();
        self.rule_background.clear();
        self.rule_background_steps.clear();
        self.block = Block::Description;
    }

    fn rule(&mut self, line: &str) {
        self.close();
        self.rule = self.take_tags().into_iter().collect();
        self.rule.push(line.to_string());
        self.rule_background.clear();
        self.rule_background_steps.clear();
        self.block = Block::Description;
    }

    fn background(&mut self, line: &str) {
        self.close();
        let tags: Vec<String> = self.take_tags().into_iter().collect();
        let (target, block) = if self.rule.is_empty() {
            (&mut self.feature_background, Block::FeatureBackground)
        } else {
            (&mut self.rule_background, Block::RuleBackground)
        };
        *target = tags;
        target.push(line.to_string());
        self.block = block;
        if let Some(steps) = self.block_steps() {
            steps.clear();
        }
    }

    fn scenario(&mut self, line: &str) {
        self.close();
        self.scenario_ids = self
            .pending_tags
            .iter()
            .filter_map(|t| t.strip_prefix('@'))
            .filter(|t| looks_like_scenario_id(t))
            .map(str::to_string)
            .collect();
        self.scenario_lines = self.take_tags().into_iter().collect();
        self.scenario_lines.push(line.to_string());
        self.scenario_steps.clear();
        self.block = Block::Scenario;
    }

    fn content(&mut self, line: &str) {
        match self.block {
            Block::Description => {}
            Block::FeatureBackground => self.feature_background.push(line.to_string()),
            Block::RuleBackground => self.rule_background.push(line.to_string()),
            Block::Scenario => self.scenario_lines.push(line.to_string()),
        }
    }

    fn block_steps(&mut self) -> Option<&mut Vec<String>> {
        match self.block {
            Block::Description => None,
            Block::FeatureBackground => Some(&mut self.feature_background_steps),
            Block::RuleBackground => Some(&mut self.rule_background_steps),
            Block::Scenario => Some(&mut self.scenario_steps),
        }
    }

    /// A step, a table row or the start of `Examples:` of the open block.
    fn tested(&mut self, line: String) {
        if let Some(steps) = self.block_steps() {
            steps.push(line);
        }
    }

    /// A line of a doc string: part of a step's argument once the block has a step, else of its description.
    fn argument(&mut self, line: &str) {
        self.content(line);
        if let Some(steps) = self.block_steps().filter(|steps| !steps.is_empty()) {
            steps.push(line.to_string());
        }
    }

    /// Digest the open scenario, if any, under its inherited context.
    fn close(&mut self) {
        if self.block != Block::Scenario {
            return;
        }
        self.block = Block::Description;
        let lines = std::mem::take(&mut self.scenario_lines);
        let mut input = String::from(SCENARIO_DIGEST_FORMAT);
        for (label, part) in [
            ("feature-tags", &self.feature_tags),
            ("background", &self.feature_background),
            ("rule", &self.rule),
            ("rule-background", &self.rule_background),
            ("scenario", &lines),
        ] {
            input.push_str("\n[");
            input.push_str(label);
            input.push(']');
            for line in part {
                input.push('\n');
                input.push_str(line);
            }
        }
        let digest = SpecDigest::of(input.as_bytes());
        let body = ScenarioBody {
            title: lines
                .iter()
                .find_map(|line| {
                    SCENARIO_HEADERS
                        .iter()
                        .find_map(|header| line.strip_prefix(header))
                })
                .map_or_default(|label| label.trim().to_string()),
            text: [
                &self.feature_tags,
                &self.feature_background,
                &self.rule,
                &self.rule_background,
                &lines,
            ]
            .into_iter()
            .flatten()
            .map(|line| shown(line))
            .collect::<Vec<_>>()
            .join("\n"),
        };
        let mut tested = String::from(STEPS_DIGEST_FORMAT);
        for line in self
            .feature_background_steps
            .iter()
            .chain(&self.rule_background_steps)
            .chain(&self.scenario_steps)
        {
            tested.push('\n');
            tested.push_str(line);
        }
        let steps = SpecDigest::of(tested.as_bytes());
        for id in std::mem::take(&mut self.scenario_ids) {
            self.steps.insert(id.clone(), steps.clone());
            self.digests.insert(id.clone(), digest.clone());
            self.bodies.insert(id, body.clone());
        }
    }
}

/// The headers that open a scenario in [`scenario_digests`]'s walk.
const SCENARIO_HEADERS: [&str; 4] = [
    "Scenario Outline:",
    "Scenario Template:",
    "Scenario:",
    "Example:",
];

/// A canonical line as a reader shows it: a table row (`|` and each cell as `<byte length>:<cell>`,
/// [`table_row`]) is its cells joined by ` | `; any other line, and a line that only looks like a row, is itself.
fn shown(line: &str) -> String {
    let Some(mut rest) = line.strip_prefix('|') else {
        return line.to_string();
    };
    let mut cells: Vec<&str> = Vec::new();
    while !rest.is_empty() {
        let Some((length, after)) = rest.split_once(':') else {
            return line.to_string();
        };
        let Ok(length) = length.parse::<usize>() else {
            return line.to_string();
        };
        let Some(cell) = after.get(..length) else {
            return line.to_string();
        };
        cells.push(cell);
        rest = &after[length..];
    }
    format!("| {} |", cells.join(" | "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "@idolive-replay-detail\nFeature: Idolive replay detail\n  # rationale comment\n\n  @idolive.replay-detail.01 @p2 @live-api\n  Scenario: Opening a replay loads its detail\n    Given the guest opens the detail\n";

    #[test]
    fn finds_headers_and_missing_provenance() {
        let scan = scan(SAMPLE);
        assert_eq!(scan.headers.len(), 2);
        assert!(!scan.headers[0].has_provenance);
        assert!(!scan.headers[1].has_provenance);
        assert_eq!(scan.missing_provenance_count(), 2);
    }

    #[test]
    fn collects_scenario_id_shaped_tags_only() {
        let scan = scan(SAMPLE);
        assert_eq!(
            scan.scenario_ids,
            vec!["idolive.replay-detail.01".to_string()]
        );
    }

    #[test]
    fn provenance_comment_immediately_after_header_is_detected() {
        let text = "Feature: X\n  # canon: {\"schema\":1,\"at\":\"2026-07-10T00:00:00Z\",\"actor\":{\"agent_id\":\"canon-fmt\"}}\n";
        let scan = scan(text);
        assert!(scan.headers[0].has_provenance);
    }

    const PROV: &str = "  # canon: {\"schema\":1,\"at\":\"2026-07-10T00:00:00Z\",\"actor\":{\"agent_id\":\"canon-fmt\"}}";

    #[test]
    fn provenance_comment_in_contiguous_tag_comment_block_above_header_is_detected() {
        let text = format!(
            "Feature: X\n{PROV}\n\n{PROV}\n  @subject:s @lane:behavior\n  @a.b.01\n  Scenario: One\n    Given a\n"
        );
        let scan = scan(&text);
        assert_eq!(scan.missing_provenance_count(), 0);
    }

    #[test]
    fn blank_line_between_leading_comment_and_header_breaks_provenance() {
        let text =
            format!("Feature: X\n{PROV}\n\n{PROV}\n\n  @a.b.01\n  Scenario: One\n    Given a\n");
        let scan = scan(&text);
        assert!(!scan.headers[1].has_provenance);
    }

    #[test]
    fn a_features_trailing_comment_never_doubles_as_the_next_scenarios_leading_one() {
        // No blank line between the Feature's own comment and the
        // scenario's tag: the comment is the Feature's, the scenario
        // has none.
        let text = format!("Feature: X\n{PROV}\n  @a.b.01\n  Scenario: One\n    Given a\n");
        let scan = scan(&text);
        assert!(scan.headers[0].has_provenance);
        assert!(!scan.headers[1].has_provenance);
    }

    #[test]
    fn provenance_in_both_positions_counts_as_one_present_state() {
        let text = format!(
            "Feature: X\n{PROV}\n\n{PROV}\n  @a.b.01\n  Scenario: One\n{PROV}\n    Given a\n"
        );
        let scan = scan(&text);
        assert_eq!(scan.headers.len(), 2);
        assert_eq!(scan.missing_provenance_count(), 0);
    }

    #[test]
    fn axis_and_unknown_namespace_tags_are_collected_but_plain_tags_are_ignored() {
        let text = "Feature: Tagged\n\n  @a.b.01 @lane:design @case:failure @foo:bar @p2\n  Scenario: One\n    Given a\n";
        let scan = scan(text);
        assert_eq!(scan.scenarios[0].lane_tags, vec!["design"]);
        assert_eq!(scan.scenarios[0].case_tags, vec!["failure"]);
        assert_eq!(
            scan.scenarios[0].unknown_namespace_tags,
            vec!["foo"],
            "`case` is a recognized axis, never counted as unknown"
        );
    }

    #[test]
    fn scenario_tag_pairs_with_its_following_header_as_title() {
        let scan = scan(SAMPLE);
        assert_eq!(
            scan.scenarios,
            vec![ScenarioScan {
                scenario_id: "idolive.replay-detail.01".to_string(),
                title: "Opening a replay loads its detail".to_string(),
                subject_tags: vec![],
                lane_tags: vec![],
                case_tags: vec![],
                proof_tags: vec![],
                flow_tags: vec![],
                formal_tags: vec![],
                unknown_namespace_tags: vec![]
            }]
        );
    }

    #[test]
    fn a_feature_level_tag_never_pairs_with_a_later_scenario() {
        // The bare `@idolive-replay-detail` tag before `Feature:` isn't
        // scenario-id-shaped so it never enters `pending_scenario_ids`
        // to begin with -- confirms the `Feature:` header doesn't
        // wrongly inherit or leak a pairing either.
        let scan = scan(SAMPLE);
        assert_eq!(
            scan.scenarios.len(),
            1,
            "only the real scenario tag pairs, not the feature-level one"
        );
    }

    #[test]
    fn a_scenario_id_shaped_tag_before_feature_is_collected_but_never_paired() {
        // A scenario-id-SHAPED tag (`@world.hotdeal.01`, which DOES
        // enter `pending_scenario_ids`) placed before `Feature:` is a
        // feature-level tag, NOT within any scenario block. It is still
        // collected into `scenario_ids` for the area-resolution check,
        // but must NEVER pair into `scenarios`: the spec pairs a tag
        // only with a `Scenario:` header it "immediately precedes,
        // within the same scenario block", so `Feature:` drains pending
        // tags. Pairing it would wrongly attach the feature tag's id to
        // a later scenario's title.
        let text = "@world.hotdeal.01\nFeature: Firstbuy hotdeal\n  # rationale\n\n  @world.hotdeal.02\n  Scenario: Buying triggers the coupon\n    Given a precondition\n";
        let scan = scan(text);
        assert!(
            scan.scenario_ids.contains(&"world.hotdeal.01".to_string()),
            "the pre-`Feature:` scenario-shaped tag is still collected for area resolution"
        );
        assert_eq!(
            scan.scenarios,
            vec![ScenarioScan {
                scenario_id: "world.hotdeal.02".to_string(),
                title: "Buying triggers the coupon".to_string(),
                subject_tags: vec![],
                lane_tags: vec![],
                case_tags: vec![],
                proof_tags: vec![],
                flow_tags: vec![],
                formal_tags: vec![],
                unknown_namespace_tags: vec![]
            }],
            "only the tag within the scenario block pairs; the pre-`Feature:` tag is drained, never paired to a later scenario"
        );
    }

    #[test]
    fn multiple_scenarios_in_one_file_each_pair_with_their_own_header() {
        let text = "Feature: Two scenarios\n\n  @a.b.01\n  Scenario: First one\n    Given a\n\n  @a.b.02\n  Scenario: Second one\n    Given b\n";
        let scan = scan(text);
        assert_eq!(
            scan.scenarios,
            vec![
                ScenarioScan {
                    scenario_id: "a.b.01".to_string(),
                    title: "First one".to_string(),
                    subject_tags: vec![],
                    lane_tags: vec![],
                    case_tags: vec![],
                    proof_tags: vec![],
                    flow_tags: vec![],
                    formal_tags: vec![],
                    unknown_namespace_tags: vec![]
                },
                ScenarioScan {
                    scenario_id: "a.b.02".to_string(),
                    title: "Second one".to_string(),
                    subject_tags: vec![],
                    lane_tags: vec![],
                    case_tags: vec![],
                    proof_tags: vec![],
                    flow_tags: vec![],
                    formal_tags: vec![],
                    unknown_namespace_tags: vec![]
                },
            ]
        );
    }

    #[test]
    fn a_subject_tag_pairs_with_its_scenario_as_a_raw_value() {
        let text =
            "Feature: Tagged\n\n  @a.b.01 @subject:payments-core\n  Scenario: One\n    Given a\n";
        let scan = scan(text);
        assert_eq!(
            scan.scenarios,
            vec![ScenarioScan {
                scenario_id: "a.b.01".to_string(),
                title: "One".to_string(),
                subject_tags: vec!["payments-core".to_string()],
                lane_tags: vec![],
                case_tags: vec![],
                proof_tags: vec![],
                flow_tags: vec![],
                formal_tags: vec![],
                unknown_namespace_tags: vec![]
            }],
            "the raw @subject: value is paired with its scenario, unvalidated"
        );
    }

    /// change.drop.13: the creation time of a scenario is the `at` of the provenance line above its tags (else the line
    /// after its header); a scenario with no readable provenance time has none, and one scenario's time never goes to another.
    #[test]
    fn a_scenarios_creation_time_is_the_at_of_its_own_provenance_line() {
        let prov = |at: &str| {
            format!(
                "# canon: {{\"schema\":1,\"at\":\"{at}\",\"actor\":{{\"agent_id\":\"canon\"}}}}"
            )
        };
        let text = format!(
            "Feature: X\n  {f}\n\n  {a}\n  @a.b.01\n  Scenario: One\n    Given a\n\n  @a.b.02\n  Scenario: Two\n  {b}\n    Given a\n\n  # canon: {{not json\n  @a.b.03\n  Scenario: Three\n    Given a\n",
            f = prov("2026-01-01T00:00:00Z"),
            a = prov("2026-02-01T00:00:00Z"),
            b = prov("2026-03-01T00:00:00Z")
        );
        let scan = scan(&text);
        let at = |id: &str| scan.created_at.get(id).map(chrono::DateTime::to_rfc3339);
        assert_eq!(at("a.b.01").as_deref(), Some("2026-02-01T00:00:00+00:00"));
        assert_eq!(at("a.b.02").as_deref(), Some("2026-03-01T00:00:00+00:00"));
        assert_eq!(
            at("a.b.03"),
            None,
            "an unreadable provenance line gives no time"
        );
    }

    #[test]
    fn flow_tags_are_collected_and_are_not_an_unknown_namespace() {
        let text = "Feature: Tagged\n\n  @a.b.01 @flow:add-login.F1 @flow:add-login.F2 @case:failure\n  Scenario: One\n    Given a\n";
        let scan = scan(text);
        assert_eq!(
            scan.scenarios[0].flow_tags,
            vec!["add-login.F1".to_string(), "add-login.F2".to_string()]
        );
        assert!(scan.scenarios[0].unknown_namespace_tags.is_empty());
    }

    #[test]
    fn formal_tags_parse_normalize_and_preserve_steps_digest_invariance() {
        let before = "Feature: Lock\n\n  @works.hold.01\n  Scenario: Claim requires notice\n    Given an active hold\n    When another actor claims it\n    Then the holder is notified\n";
        let after = "Feature: Lock\n\n  @works.hold.01 @formal(./models//works_hold.qnt#inv_no_silent_hijack) @formal(proofs\\Lease\\Proofs.lean#exclusivity)\n  Scenario: Claim requires notice\n    Given an active hold\n    When another actor claims it\n    Then the holder is notified\n";

        let scanned = scan(after);
        assert_eq!(scanned.scenarios.len(), 1);
        assert!(scanned.scenarios[0].unknown_namespace_tags.is_empty());
        assert_eq!(
            scanned.scenarios[0].formal_tags,
            vec![
                "./models//works_hold.qnt#inv_no_silent_hijack".to_string(),
                "proofs\\Lease\\Proofs.lean#exclusivity".to_string(),
            ]
        );
        let parsed: Vec<FormalTag> = scanned.scenarios[0]
            .parsed_formal_tags()
            .into_iter()
            .map(|res| res.expect("valid formal tag"))
            .collect();
        assert_eq!(
            parsed,
            vec![
                FormalTag {
                    path: "models/works_hold.qnt".to_string(),
                    property: "inv_no_silent_hijack".to_string(),
                },
                FormalTag {
                    path: "proofs/Lease/Proofs.lean".to_string(),
                    property: "exclusivity".to_string(),
                },
            ]
        );
        assert_eq!(
            parsed[0].canonical(),
            "@formal(models/works_hold.qnt#inv_no_silent_hijack)"
        );

        let map = formal_tags_of(after);
        assert_eq!(map["works.hold.01"].len(), 2);

        // Changing @formal(...) tags updates scenario_digest (invalidating reviews)
        // while keeping steps_digest identical (preserving existing test evidence).
        let d_before = feature_digests(before);
        let d_after = feature_digests(after);
        assert_ne!(
            d_before.scenarios["works.hold.01"],
            d_after.scenarios["works.hold.01"]
        );
        assert_eq!(
            d_before.steps["works.hold.01"],
            d_after.steps["works.hold.01"]
        );
    }

    #[test]
    fn formal_tag_parser_rejects_malformed_and_unsafe_paths() {
        for bad in [
            "formal(models/a.qnt#inv",
            "@formal()",
            "@formal(models/a.qnt)",
            "@formal(#inv)",
            "@formal(models/a.qnt#)",
            "@formal(models/a.qnt#a#b)",
            "@formal(../escape.qnt#inv)",
            "@formal(/abs/model.qnt#inv)",
            "@formal(C:/win/model.qnt#inv)",
            "@formal(models/dir/#inv)",
            "@formal(models/a.qnt#bad prop)",
        ] {
            FormalTag::parse(bad).expect_err(&format!("must reject {bad:?}"));
        }
    }

    #[test]
    fn multiple_subject_tags_on_one_scenario_are_all_collected_in_source_order() {
        // The scan is a pure lexer: it collects every raw value; the
        // "first wins + named violation" rule is `canon inventory
        // sync`'s, not this module's.
        let text = "Feature: Tagged\n\n  @a.b.01 @subject:first @subject:second\n  Scenario: One\n    Given a\n";
        let scan = scan(text);
        assert_eq!(
            scan.scenarios[0].subject_tags,
            vec!["first".to_string(), "second".to_string()]
        );
    }

    #[test]
    fn a_subject_tag_before_feature_never_leaks_to_a_later_scenario() {
        let text = "@subject:leaked\nFeature: Tagged\n\n  @a.b.01\n  Scenario: One\n    Given a\n";
        let scan = scan(text);
        assert!(
            scan.scenarios[0].subject_tags.is_empty(),
            "a pre-Feature subject tag is drained, never paired"
        );
    }

    #[test]
    fn source_digest_is_stable_across_repeated_scans_of_unmodified_bytes() {
        let bytes = SAMPLE.as_bytes();
        let first = source_digest(bytes);
        let second = source_digest(bytes);
        assert_eq!(
            first, second,
            "the same unmodified bytes must digest identically every time"
        );
        assert_eq!(
            first,
            SpecDigest::of(bytes),
            "source_digest is exactly SpecDigest::of over the raw bytes"
        );
    }

    #[test]
    fn source_digest_changes_when_file_bytes_change() {
        let unchanged = source_digest(SAMPLE.as_bytes());
        let changed = source_digest(format!("{SAMPLE}\n  # an added line\n").as_bytes());
        assert_ne!(
            unchanged, changed,
            "any byte-level edit must change the digest"
        );
    }

    const RULED: &str = "@feature-tag\nFeature: Cart\n  Some description.\n\n  Background:\n    Given an empty cart\n\n  # canon: {\"schema\":1}\n  @a.b.01 @case:happy\n  Scenario: One\n    Given a\n    \"\"\"\n    # kept inside a doc string\n\n    \"\"\"\n\n  @a.b.02\n  Scenario Outline: Two\n    Given <n>\n    @examples-tag\n    Examples:\n      | n |\n      | 1 |\n\n  @rule-tag\n  Rule: Within a rule\n    Background:\n      Given a rule background\n\n    @a.b.03\n    Example: Three\n      Given c\n";

    fn digests_of(text: &str) -> BTreeMap<String, SpecDigest> {
        let digests = scenario_digests(text);
        assert_eq!(
            digests.keys().map(String::as_str).collect::<Vec<_>>(),
            ["a.b.01", "a.b.02", "a.b.03"],
            "{digests:?}"
        );
        digests
    }

    /// Appending or editing a sibling scenario, the Feature's header or
    /// description, comments, blank lines and indentation leave a
    /// scenario's digest alone.
    #[test]
    fn a_scenario_digest_ignores_siblings_and_formatting() {
        let base = digests_of(RULED);
        let appended = scenario_digests(&format!(
            "{RULED}\n    @a.b.04\n    Scenario: Four\n      Given d\n"
        ));
        assert_eq!(appended["a.b.01"], base["a.b.01"]);
        assert_eq!(
            appended["a.b.03"], base["a.b.03"],
            "a scenario appended to the same Rule leaves its sibling alone"
        );
        let sibling = digests_of(&RULED.replace("Given <n>", "Given <n> items"));
        assert_eq!(
            (sibling["a.b.01"].clone(), sibling["a.b.03"].clone()),
            (base["a.b.01"].clone(), base["a.b.03"].clone())
        );
        assert_ne!(sibling["a.b.02"], base["a.b.02"]);
        let reformatted = digests_of(
            &RULED
                .replace(
                    "Feature: Cart\n  Some description.",
                    "Feature: Shopping cart\n  Another description.",
                )
                .replace(
                    "# canon: {\"schema\":1}",
                    "# canon: {\"schema\":1,\"at\":\"x\"}",
                )
                .replace("    Given a\n", "        Given a   \n\n"),
        );
        assert_eq!(reformatted, base);
    }

    /// A scenario's own steps, tags, doc string, examples and their tags
    /// move only that scenario's digest.
    #[test]
    fn a_scenario_digest_covers_its_own_block_and_tags() {
        let base = digests_of(RULED);
        for (from, to, moved) in [
            ("    Given a\n", "    Given b\n", "a.b.01"),
            ("@a.b.01 @case:happy", "@a.b.01 @case:failure", "a.b.01"),
            (
                "# kept inside a doc string",
                "# changed inside a doc string",
                "a.b.01",
            ),
            ("| 1 |", "| 2 |", "a.b.02"),
            ("@examples-tag", "@other-examples-tag", "a.b.02"),
            ("Given c", "Given cc", "a.b.03"),
        ] {
            let edited = digests_of(&RULED.replace(from, to));
            for id in ["a.b.01", "a.b.02", "a.b.03"] {
                assert_eq!(edited[id] != base[id], id == moved, "{from} → {to}: {id}");
            }
        }
    }

    /// A Background, a Rule and the Feature's tags are inherited context:
    /// editing the Feature Background moves every scenario, editing a
    /// Rule or its Background moves only that Rule's scenarios.
    #[test]
    fn a_scenario_digest_covers_the_context_it_inherits() {
        let base = digests_of(RULED);
        for (from, to, moved) in [
            (
                "Given an empty cart",
                "Given a full cart",
                &["a.b.01", "a.b.02", "a.b.03"][..],
            ),
            (
                "@feature-tag",
                "@other-feature-tag",
                &["a.b.01", "a.b.02", "a.b.03"][..],
            ),
            (
                "Given a rule background",
                "Given another rule background",
                &["a.b.03"][..],
            ),
            (
                "Rule: Within a rule",
                "Rule: Within another rule",
                &["a.b.03"][..],
            ),
            ("@rule-tag", "@other-rule-tag", &["a.b.03"][..]),
        ] {
            let edited = digests_of(&RULED.replace(from, to));
            for id in ["a.b.01", "a.b.02", "a.b.03"] {
                assert_eq!(
                    edited[id] != base[id],
                    moved.contains(&id),
                    "{from} → {to}: {id}"
                );
            }
        }
    }

    /// Layout never counts: re-aligned table cells, reordered or re-wrapped
    /// tags, and a doc string moved as a whole (delimiters with it).
    #[test]
    fn a_scenario_digest_ignores_table_alignment_tag_order_and_doc_string_placement() {
        let base = digests_of(RULED);
        for (from, to) in [
            ("      | n |\n      | 1 |", "      |n|\n  |   1    |"),
            ("@a.b.01 @case:happy", "@case:happy   @a.b.01"),
            (
                "@a.b.01 @case:happy",
                "@case:happy\n  @a.b.01 @case:happy # a trailing comment",
            ),
            (
                "    \"\"\"\n    # kept inside a doc string\n\n    \"\"\"",
                "        \"\"\"\n        # kept inside a doc string\n\n        \"\"\"",
            ),
        ] {
            assert!(RULED.contains(from), "{from}");
            assert_eq!(digests_of(&RULED.replace(from, to)), base, "{from} → {to}");
        }
    }

    /// Values always count: a cell value, an escaped pipe, a tag, and
    /// whitespace inside a doc string (its relative indentation and
    /// trailing spaces).
    #[test]
    fn a_scenario_digest_counts_cell_values_and_doc_string_whitespace() {
        let base = digests_of(RULED);
        for (from, to, moved) in [
            ("| 1 |", "| 1 | 2 |", "a.b.02"),
            ("| 1 |", "| 1\\|2 |", "a.b.02"),
            ("@examples-tag", "@examples-tag @more", "a.b.02"),
            (
                "    # kept inside a doc string",
                "      # kept inside a doc string",
                "a.b.01",
            ),
            (
                "    # kept inside a doc string",
                "    # kept inside a doc string  ",
                "a.b.01",
            ),
        ] {
            assert!(RULED.contains(from), "{from}");
            let edited = digests_of(&RULED.replace(from, to));
            for id in ["a.b.01", "a.b.02", "a.b.03"] {
                assert_eq!(edited[id] != base[id], id == moved, "{from} → {to}: {id}");
            }
        }
        assert_ne!(
            table_row("| a\\|b |"),
            table_row("| a | b |"),
            "an escaped pipe is part of one cell"
        );
        assert_eq!(
            table_row("|  a  |b\\\\|"),
            "|1:a2:b\\",
            "cells are trimmed and unescaped"
        );
    }

    /// A body holds what the digest covers, with a table row as its cells: the inherited Feature tags and
    /// Background, the Rule header and Background, and the scenario's own tags, header, steps and Examples.
    #[test]
    fn a_scenario_body_holds_what_its_digest_covers() {
        let bodies = scenario_bodies(RULED);
        assert_eq!(
            bodies.keys().map(String::as_str).collect::<Vec<_>>(),
            ["a.b.01", "a.b.02", "a.b.03"]
        );
        assert_eq!(bodies["a.b.01"].title, "One");
        assert_eq!(bodies["a.b.03"].title, "Three");
        assert_eq!(
            bodies["a.b.01"].text,
            "@feature-tag\nBackground:\nGiven an empty cart\n@a.b.01 @case:happy\nScenario: One\nGiven a\n\"\"\"\n# kept inside a doc string\n\n\"\"\""
        );
        assert_eq!(
            bodies["a.b.02"].text,
            "@feature-tag\nBackground:\nGiven an empty cart\n@a.b.02\nScenario Outline: Two\nGiven <n>\n@examples-tag\nExamples:\n| n |\n| 1 |"
        );
        assert_eq!(
            bodies["a.b.03"].text,
            "@feature-tag\nBackground:\nGiven an empty cart\n@rule-tag\nRule: Within a rule\nBackground:\nGiven a rule background\n@a.b.03\nExample: Three\nGiven c"
        );
        assert_eq!(shown("|1:a2:bc"), "| a | bc |");
        assert_eq!(
            shown("|9:a"),
            "|9:a",
            "a line that only looks like a row is itself"
        );
    }
}
