//! The contract of a brief (0.62): what an approval or a plan review binds, so that an edit outside it leaves both
//! standing.
//!
//! The contract is the brief's kind and its contract sections: a feature's seven, for a chore also Category,
//! Invariants and Checks, and every section the repository requires ([`required_sections`]), wherever it sits. A `##`
//! heading that is none of these is text of the section above it. Outside are `## Materials`, the frontmatter, the
//! title, canon's approval line and the one `Source:` line above the first section, in a paragraph of its own
//! ([`source_of`]); anything else above the first section is bound as [`PREAMBLE`]. A brief with fewer than two known
//! sections is bound [`WHOLE`], as written.
//!
//! Each section is compared after `normalise`: line endings, blank lines, wrapping and repeated spaces are gone,
//! while list items, headings, table rows, quotes, nesting and code blocks remain. Sections are keyed by name, so
//! moving a whole section changes nothing.
//!
//! [`standing`] is the one judgement of a recorded digest: a record of 0.62 carries what it read ([`BriefRead`]); one
//! of 0.61 holds a digest of the whole file, matched against the brief now and then against its committed versions.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use canon_model::files::brief::{
    BriefContract, BriefRead, CHORE_SECTIONS, FEATURE_SECTIONS, FIX_SECTIONS, Kind, MATERIALS,
    SectionDef, Touch, TouchEntry,
};
use schemars::JsonSchema;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::brief::{Brief, h2_text, parse};
use crate::markdown::{fence_of, field_lines, without_field};

/// The name of the contract text between the title and the first section.
pub const PREAMBLE: &str = "the text above the first section";
/// The name of the one part of a brief with fewer than two known sections.
pub const WHOLE: &str = "the whole brief";

/// The first line of what a contract digest is over: it keeps a contract digest apart from any whole-file one.
const HEADER: &str = "canon brief contract 1\n";

/// The order changed sections are named in; a section the repository requires follows these, by name.
const ORDER: [&str; 14] = [
    PREAMBLE,
    "Intent",
    "Category",
    "Invariants",
    "Checks",
    "Problem",
    "Fix",
    "Verification",
    "Desired outcome",
    "User flow",
    "Step detail",
    "Acceptance",
    "Questions and assumptions",
    "Out of scope",
];

// ───────────────────────────── layout ─────────────────────────────

/// One stretch of a brief: the text above the first section, or a section with its heading line first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The section's name, or [`PREAMBLE`].
    pub name: String,
    /// Whether it is contract: false for Materials alone.
    pub bound: bool,
    /// Its lines, 0-based, as [`parse`] counts them.
    pub lines: Range<usize>,
}

/// Where the text of a brief sits against its contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub kind: Kind,
    /// Fewer than two known sections: the brief is bound whole, and [`Self::parts`] is empty.
    pub whole: bool,
    /// The text above the first section, then each section in file order.
    pub parts: Vec<Part>,
    /// The `# ` title, 0-based: outside the contract.
    pub title_line: Option<usize>,
    /// The one `Source:` line above the first section ([`source_of`]): outside the contract.
    pub source_line: Option<usize>,
    /// canon's approval line ([`approval_line`]): outside the contract.
    pub approval_line: Option<usize>,
    /// The `##` headings that sit in no contract section (above the first one, or under Materials), with their
    /// 1-based line: what blocks a draft.
    pub stray_headings: Vec<(usize, String)>,
}

/// The layout of `text` in a repository that requires the sections `required`.
pub fn layout(text: &str, required: &[String]) -> Layout {
    let text = unix_endings(text);
    layout_of(&text, &parse(&text), required)
}

fn layout_of(text: &str, brief: &Brief, required: &[String]) -> Layout {
    let mut layout = Layout {
        kind: brief.kind,
        whole: brief.sections.is_empty(),
        parts: Vec::new(),
        title_line: None,
        source_line: None,
        approval_line: approval_line(text),
        stray_headings: Vec::new(),
    };
    if layout.whole {
        return layout;
    }
    let body_start = brief.frontmatter.as_ref().map_or(0, |front| front.end_line);
    let end = brief.lines.len();
    let mut current = Part {
        name: PREAMBLE.to_string(),
        bound: true,
        lines: body_start..end,
    };
    for (index, line) in brief.lines.iter().enumerate().skip(body_start) {
        let Some(heading) = h2_text(&line.text) else {
            continue;
        };
        if let Some((name, bound)) = section_of(brief.kind, heading, required) {
            current.lines.end = index;
            let next = Part {
                name: name.to_string(),
                bound,
                lines: index..end,
            };
            layout.parts.push(std::mem::replace(&mut current, next));
        } else if layout.parts.is_empty() || !current.bound {
            layout.stray_headings.push((line.no, heading.to_string()));
        }
    }
    layout.parts.push(current);
    let mut preamble = layout.parts[0].lines.clone();
    layout.title_line = preamble.find(|&index| is_title(&brief.lines[index].text));
    layout.source_line = source(brief, text)
        .map(|(index, _)| index)
        .filter(|&index| no_section_above(brief, index));
    layout
}

/// The section the `##` heading text `heading` starts in a brief of `kind`, and whether it is contract: `None` for a
/// heading that is body of the section above. canon's own headings compare exactly; a required title compares as
/// `brief.conditional-ref` finds it, without regard to ASCII case.
fn section_of<'a>(kind: Kind, heading: &str, required: &'a [String]) -> Option<(&'a str, bool)> {
    if heading == MATERIALS.heading {
        return Some((MATERIALS.heading, false));
    }
    let extra: &[SectionDef] = match kind {
        Kind::Chore => &CHORE_SECTIONS,
        Kind::Fix => &FIX_SECTIONS,
        Kind::Feature => &[],
    };
    if let Some(def) = FEATURE_SECTIONS
        .iter()
        .chain(extra)
        .find(|def| def.heading == heading)
    {
        return Some((def.heading, true));
    }
    let title = title_of(heading);
    required
        .iter()
        .map(|wanted| wanted.trim())
        .find(|wanted| {
            wanted.eq_ignore_ascii_case(title) && !wanted.eq_ignore_ascii_case(MATERIALS.heading)
        })
        .map(|wanted| (wanted, true))
}

/// A heading's title without a closing run of `#` and without a `{#id}`.
fn title_of(heading: &str) -> &str {
    let mut text = heading.trim();
    let closing = text.trim_end_matches('#');
    if closing.len() < text.len() && (closing.is_empty() || closing.ends_with([' ', '\t'])) {
        text = closing.trim_end();
    }
    if let Some(open) = text.rfind("{#")
        && let Some(id) = text[open + 2..].strip_suffix('}')
        && !id.is_empty()
        && !id.contains(char::is_whitespace)
    {
        text = text[..open].trim_end();
    }
    text
}

fn is_title(line: &str) -> bool {
    let (columns, text) = indented(line);
    columns <= 3 && (text.starts_with("# ") || text.starts_with("#\t"))
}

/// The 0-based line canon's approval wrote: the last `Approved:` line that ends in a brief digest, else an `Approved:`
/// line that is the last line with text (one of before 0.19, with no digest). Every other line that starts
/// `Approved:` is text of the brief.
pub fn approval_line(text: &str) -> Option<usize> {
    let lines: Vec<(usize, &str)> = field_lines(text, "Approved:").collect();
    if let Some((index, _)) = lines.iter().rev().find(|(_, value)| ends_in_digest(value)) {
        return Some(*index);
    }
    let (index, _) = lines.last()?;
    text.lines()
        .skip(index + 1)
        .all(|line| line.trim().is_empty())
        .then_some(*index)
}

fn ends_in_digest(value: &str) -> bool {
    value
        .strip_suffix(')')
        .and_then(|inner| inner.rsplit_once("(brief sha256:"))
        .is_some_and(|(_, hex)| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The pointer to an external plan the brief `text` carries (0.17 D3): what its first `Source:` line that starts a
/// paragraph and stands alone in it says, wherever it sits. A `Source:` line inside a paragraph is text. Only a pointer
/// above the first section is outside the contract ([`Layout::source_line`]); one in a section is bound with it.
pub fn source_of(text: &str) -> Option<String> {
    let text = unix_endings(text);
    source(&parse(&text), &text).map(|(_, value)| value.to_string())
}

/// The 0-based line of [`source_of`] and what it says; `text` has `\n` line endings and `brief` is its parse, whose
/// lines are blank where a comment, a fence or the frontmatter stands.
fn source<'t>(brief: &Brief, text: &'t str) -> Option<(usize, &'t str)> {
    let body_start = brief.frontmatter.as_ref().map_or(0, |front| front.end_line);
    // A blank line or a heading ends the paragraph on either side; a rule does only above, since below it would make
    // the line a setext heading.
    let ends_block = |line: &str| {
        let (columns, text) = indented(line);
        text.is_empty() || (columns <= 3 && is_heading(text))
    };
    field_lines(text, "Source:")
        .filter(|&(index, _)| index >= body_start)
        .find(|&(index, _)| {
            indented(&brief.lines[index].text).0 <= 3
                && index.checked_sub(1).is_none_or(|above| {
                    let above = &brief.lines[above].text;
                    ends_block(above) || is_rule(above.trim())
                })
                && brief
                    .lines
                    .get(index + 1)
                    .is_none_or(|below| ends_block(&below.text))
        })
}

/// Whether no `##` heading stands above the 0-based line `index`.
fn no_section_above(brief: &Brief, index: usize) -> bool {
    brief.lines[..index]
        .iter()
        .all(|line| h2_text(&line.text).is_none())
}

/// `text` without a byte-order mark and with `\n` line endings.
fn unix_endings(text: &str) -> Cow<'_, str> {
    let text = text.trim_start_matches('\u{feff}');
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

// ───────────────────────────── the contract ─────────────────────────────

/// The contract of the brief `text` in a repository that requires the sections `required`.
pub fn contract(text: &str, required: &[String]) -> BriefContract {
    let text = unix_endings(text);
    let brief = parse(&text);
    let layout = layout_of(&text, &brief, required);
    let lines: Vec<&str> = text.lines().collect();
    let mut bodies: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if layout.whole {
        let kept: Vec<&str> = lines
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != layout.approval_line)
            .map(|(_, line)| *line)
            .collect();
        bodies.insert(
            WHOLE.to_string(),
            vec![kept.join("\n").trim_end().to_string()],
        );
    } else {
        let outside = [layout.title_line, layout.source_line, layout.approval_line];
        for part in layout.parts.into_iter().filter(|part| part.bound) {
            let kept: Vec<&str> = part
                .lines
                .filter(|index| !outside.contains(&Some(*index)))
                .map(|index| lines[index])
                .collect();
            let body = normalise(&kept);
            if !body.is_empty() {
                bodies.entry(part.name).or_default().push(body);
            }
        }
    }
    BriefContract {
        kind: brief.kind,
        sections: bodies
            .into_iter()
            .map(|(name, mut same)| {
                // Two sections of one name are reordered like any others.
                same.sort_unstable();
                let mut hasher = Sha256::new();
                for body in &same {
                    hasher.update(Sha256::digest(body.as_bytes()));
                }
                (
                    name,
                    format!("sha256:{}", canon_model::hex_lower(hasher.finalize())),
                )
            })
            .collect(),
    }
}

/// The bytes [`digest`] is over; a chore review pins the `SpecDigest` of them.
pub fn canonical(contract: &BriefContract) -> String {
    let mut out = format!("{HEADER}kind {}\n", contract.kind.as_str());
    for (name, section) in &contract.sections {
        out.push_str(section);
        out.push(' ');
        out.push_str(name);
        out.push('\n');
    }
    out
}

/// `sha256:<hex>` of a contract: the one digest `canon briefs get --body` prints and every record holds.
pub fn digest(contract: &BriefContract) -> String {
    sha256(canonical(contract).as_bytes())
}

fn sha256(bytes: &[u8]) -> String {
    canon_model::sha256_digest(bytes)
}

/// Whether two digests are the same, with or without the `sha256:` a chore's pin leaves out.
fn same_digest(a: &str, b: &str) -> bool {
    a.trim_start_matches("sha256:")
        .eq_ignore_ascii_case(b.trim_start_matches("sha256:"))
}

// ───────────────────────────── normalisation ─────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Container {
    Quote,
    /// A list item: the columns its later lines are indented by.
    Item(usize),
}

/// What one line is to the blocks of its section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// No text: a blank line, or a quote mark that stands alone.
    Blank,
    /// The first line of a paragraph, an item, a heading, a table row or a code block.
    Starts { heading: bool },
    /// A later line of the block above.
    Continues,
}

#[derive(Debug, Clone, Copy)]
struct Fence {
    ch: char,
    run: usize,
    indent: usize,
}

/// The blocks of one section, written one per line behind the containers it sits in.
#[derive(Debug, Default)]
struct Blocks {
    out: String,
    /// Where in `out` the last block's own text starts, behind its containers.
    text: usize,
    open: Vec<Container>,
    /// Of each open container the block that opened it, counted from 0; `None` of a quote, which has no text.
    openers: Vec<Option<usize>>,
    /// The blocks started so far.
    started: usize,
    /// The last block is text a later line may continue.
    paragraph: bool,
    /// A blank line since the last line written.
    blank: bool,
    table: bool,
    fence: Option<Fence>,
}

/// The markdown `lines` with everything an edit may change freely taken out: blank lines, the place a line wraps, and
/// repeated spaces. A block is one line of the result; a code block is kept as written.
fn normalise(lines: &[&str]) -> String {
    let mut blocks = Blocks::default();
    for (index, line) in lines.iter().enumerate() {
        blocks.line(line, lines.get(index + 1).copied());
    }
    blocks.out
}

/// One block of the contract: a paragraph, the text of a list item, a heading, a table row or a whole code block, its
/// wrapped lines joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// The name of its contract section, or [`WHOLE`].
    pub section: String,
    /// Its first line and the one after its last, 0-based.
    pub lines: Range<usize>,
    /// What it stands under: each heading below the section's own, then the text of each list item it is part of.
    pub under: Vec<String>,
    pub text: String,
}

/// The blocks of the contract of the brief `text`, in file order. A brief bound whole is one section, without its frontmatter.
pub fn blocks(text: &str, required: &[String]) -> Vec<Block> {
    let text = unix_endings(text);
    let brief = parse(&text);
    let layout = layout_of(&text, &brief, required);
    let lines: Vec<&str> = text.lines().collect();
    let body = brief.frontmatter.as_ref().map_or(0, |front| front.end_line);
    let outside = [layout.title_line, layout.source_line, layout.approval_line];
    let parts = if layout.whole {
        vec![Part {
            name: WHOLE.to_string(),
            bound: true,
            lines: body..lines.len(),
        }]
    } else {
        layout.parts
    };
    let mut found = Vec::new();
    for part in parts.into_iter().filter(|part| part.bound) {
        let kept: Vec<usize> = part
            .lines
            .clone()
            .filter(|index| !outside.contains(&Some(*index)))
            .collect();
        blocks_of(&part, &kept, &lines, &mut found);
    }
    found
}

/// Adds the blocks of `part`, whose lines are those of `lines` at `kept`, to `found`.
fn blocks_of(part: &Part, kept: &[usize], lines: &[&str], found: &mut Vec<Block>) {
    let first = found.len();
    let mut blocks = Blocks::default();
    // The headings open here: how deep each is, and the block it is.
    let mut headings: Vec<(usize, usize)> = Vec::new();
    // Where in `blocks.out` the text of the last block starts.
    let mut start = 0;
    for (at, &index) in kept.iter().enumerate() {
        let next = kept.get(at + 1).map(|&next| lines[next]);
        let end = blocks.out.len();
        match blocks.line(lines[index], next) {
            Step::Blank => {}
            Step::Continues => {
                if let Some(block) = found.last_mut() {
                    block.lines.end = index + 1;
                }
            }
            Step::Starts { heading } => {
                if let Some(block) = found[first..].last_mut() {
                    block.text = blocks.out[start..end].trim().to_string();
                }
                start = blocks.text;
                let this = found.len();
                let governs = heading && blocks.open.is_empty();
                let depth = blocks.out[start..]
                    .bytes()
                    .take_while(|b| *b == b'#')
                    .count();
                if governs {
                    headings.retain(|(above, _)| *above < depth);
                }
                let items = blocks.openers.iter().flatten().map(|opener| first + opener);
                let under = headings
                    .iter()
                    .map(|&(_, block)| block)
                    .chain(items.filter(|&opener| opener != this))
                    .map(|block| found[block].text.clone())
                    .collect();
                // The heading that names the section is no text of it.
                if governs && (part.name == WHOLE || index != part.lines.start) {
                    headings.push((depth, this));
                }
                found.push(Block {
                    section: part.name.clone(),
                    lines: index..index + 1,
                    under,
                    text: String::new(),
                });
            }
        }
    }
    if let Some(block) = found[first..].last_mut() {
        block.text = blocks.out[start..].trim().to_string();
    }
}

impl Blocks {
    /// How many of the open containers `line` continues, and what is left of it inside them.
    fn enter<'l>(&self, line: &'l str) -> (usize, &'l str) {
        let mut rest = line;
        for (matched, container) in self.open.iter().enumerate() {
            match container {
                Container::Quote => match quoted(rest) {
                    Some(inner) => rest = inner,
                    None => return (matched, rest),
                },
                Container::Item(width) => {
                    let (columns, text) = indented(rest);
                    if text.is_empty() {
                        rest = "";
                    } else if columns >= *width {
                        rest = dedent(rest, *width);
                    } else {
                        return (matched, rest);
                    }
                }
            }
        }
        (self.open.len(), rest)
    }

    fn line(&mut self, line: &str, next: Option<&str>) -> Step {
        let (matched, mut rest) = self.enter(line);
        if let Some(fence) = self.fence {
            if matched == self.open.len() {
                let closes = fence_of(rest)
                    .is_some_and(|(ch, run, bare)| bare && ch == fence.ch && run >= fence.run);
                self.out.push('\n');
                if closes {
                    self.out.push_str(rest.trim());
                    self.fence = None;
                } else {
                    self.out.push_str(dedent(rest, fence.indent));
                }
                return Step::Continues;
            }
            // The quote or item that held the fence ended, and the fence with it.
            self.fence = None;
        }
        if indented(rest).1.is_empty() {
            self.blank = true;
            self.table = false;
            return Step::Blank;
        }
        let continues = self.paragraph && !self.blank;
        let mut new: Vec<(Container, &str)> = Vec::new();
        loop {
            let (columns, text) = indented(rest);
            if columns > 3 {
                break;
            }
            if let Some(inner) = quoted(rest) {
                new.push((Container::Quote, ">"));
                rest = inner;
                continue;
            }
            if is_rule(text) {
                break;
            }
            let Some((length, number)) = list_marker(text) else {
                break;
            };
            let after = &text[length..];
            let (pad, content) = indented(after);
            // A wrapped line that starts `2026.` is still text: only `1.` and a bullet with text start a list there.
            let interrupts = continues && matched == self.open.len() && new.is_empty();
            if interrupts && (content.is_empty() || number.is_some_and(|n| n != 1)) {
                break;
            }
            let pad_width = if content.is_empty() || pad > 4 {
                1
            } else {
                pad
            };
            new.push((
                Container::Item(columns + length + pad_width),
                &text[..length],
            ));
            rest = if pad > 4 { dedent(after, 1) } else { content };
        }
        let (columns, text) = indented(rest);
        if text.is_empty()
            && new
                .iter()
                .all(|(container, _)| *container == Container::Quote)
        {
            self.close_to(matched);
            self.open
                .extend(new.iter().map(|(container, _)| *container));
            self.openers.resize(self.open.len(), None);
            self.blank = true;
            self.table = false;
            return Step::Blank;
        }
        let fence = if columns <= 3 { fence_of(text) } else { None };
        let code = columns >= 4 && !(continues && new.is_empty());
        let block_start = fence.is_some() || (columns <= 3 && (is_heading(text) || is_rule(text)));
        let delimiter_next =
            next.is_some_and(|next| is_delimiter(next.trim_start_matches([' ', '\t', '>'])));
        let same = new.is_empty() && matched == self.open.len();
        let opens_table = is_delimiter(text) || (text.contains('|') && delimiter_next);
        let row =
            !block_start && !code && (text.starts_with('|') || opens_table || (self.table && same));
        let plain = !block_start && !code && !row && !text.is_empty();
        // Text continues the paragraph above across a blank line in the same containers, and lazily without one.
        if plain && self.paragraph && new.is_empty() && (continues || same) {
            let parted = self.blank;
            self.blank = false;
            let end = self.out.len();
            self.join(&squeeze(text));
            if !parted {
                return Step::Continues;
            }
            self.text = end;
            self.started += 1;
            return Step::Starts { heading: false };
        }
        self.close_to(matched);
        self.out.push('\n');
        for container in &self.open {
            self.out.push_str(match container {
                Container::Quote => "> ",
                Container::Item(_) => "  ",
            });
        }
        for (container, marker) in new {
            self.out.push_str(marker);
            self.out.push(' ');
            self.open.push(container);
            self.openers
                .push((container != Container::Quote).then_some(self.started));
        }
        self.text = self.out.len();
        self.started += 1;
        if let Some((ch, run, _)) = fence {
            self.out.push_str(text.trim_end());
            self.fence = Some(Fence {
                ch,
                run,
                indent: columns,
            });
        } else if code {
            self.out.push('\t');
            self.out.push_str(dedent(rest, 4));
        } else {
            self.out.push_str(&squeeze(text));
        }
        // An item whose marker stands alone takes its text from the next line.
        self.paragraph = plain || text.is_empty();
        self.table = row && (self.table || opens_table);
        self.blank = false;
        Step::Starts {
            heading: columns <= 3 && is_heading(text),
        }
    }

    /// Leaves the containers after the first `depth`.
    fn close_to(&mut self, depth: usize) {
        self.open.truncate(depth);
        self.openers.truncate(depth);
    }

    /// `text` after the paragraph above: one space, none where Japanese or Chinese wraps.
    fn join(&mut self, text: &str) {
        if let (Some(last), Some(first)) = (self.out.chars().next_back(), text.chars().next())
            && last != ' '
            && !glued(last, first)
        {
            self.out.push(' ');
        }
        self.out.push_str(text);
    }
}

/// The columns of white space `line` starts with (a tab goes to the next multiple of four), and what follows them.
fn indented(line: &str) -> (usize, &str) {
    let mut columns = 0;
    for (at, c) in line.char_indices() {
        match c {
            ' ' => columns += 1,
            '\t' => columns += 4 - columns % 4,
            _ => return (columns, &line[at..]),
        }
    }
    (columns, "")
}

/// `line` without up to `columns` columns of leading white space.
fn dedent(line: &str, columns: usize) -> &str {
    let mut done = 0;
    for (at, c) in line.char_indices() {
        match c {
            ' ' if done < columns => done += 1,
            '\t' if done < columns => done += 4 - done % 4,
            _ => return &line[at..],
        }
    }
    ""
}

/// What follows the `>` of a block quote line.
fn quoted(line: &str) -> Option<&str> {
    let (columns, text) = indented(line);
    if columns > 3 {
        return None;
    }
    let inner = text.strip_prefix('>')?;
    Some(inner.strip_prefix(' ').unwrap_or(inner))
}

/// The list marker `text` starts with: its length, and its number when it is an ordered one.
fn list_marker(text: &str) -> Option<(usize, Option<u32>)> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (length, number) = if digits == 0 {
        (text.starts_with(['-', '+', '*']).then_some(1)?, None)
    } else if digits <= 9 && text[digits..].starts_with(['.', ')']) {
        (digits + 1, text[..digits].parse().ok())
    } else {
        return None;
    };
    matches!(text[length..].chars().next(), None | Some(' ' | '\t')).then_some((length, number))
}

fn is_heading(text: &str) -> bool {
    let hashes = text.len() - text.trim_start_matches('#').len();
    (1..=6).contains(&hashes) && matches!(text[hashes..].chars().next(), None | Some(' ' | '\t'))
}

/// A thematic break or a setext underline: a line no text joins.
fn is_rule(text: &str) -> bool {
    let mut mark = None;
    let mut count = 0usize;
    for c in text.chars().filter(|c| !matches!(c, ' ' | '\t')) {
        if *mark.get_or_insert(c) != c {
            return false;
        }
        count += 1;
    }
    match mark {
        Some('=') => true,
        Some('-' | '*' | '_') => count >= 3,
        _ => false,
    }
}

/// The `|---|:--|` row under a table's header.
fn is_delimiter(text: &str) -> bool {
    text.contains('|')
        && text.contains('-')
        && text
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

/// `text` with each run of spaces and tabs as one space, and none at either end.
fn squeeze(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split([' ', '\t']).filter(|word| !word.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Whether a line wrap between `a` and `b` stands for no space: kana or full-width punctuation on either side, or
/// Chinese characters on both. Korean puts spaces between words, so a wrap next to Hangul is a space.
fn glued(a: char, b: char) -> bool {
    !is_hangul(a)
        && !is_hangul(b)
        && (is_kana_or_fullwidth(a) || is_kana_or_fullwidth(b) || (is_han(a) && is_han(b)))
}

fn is_kana_or_fullwidth(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{FF00}'..='\u{FF9F}' | '\u{FFE0}'..='\u{FFE6}')
}

/// A Chinese character or a Bopomofo letter.
fn is_han(c: char) -> bool {
    matches!(c, '\u{3100}'..='\u{312F}' | '\u{31A0}'..='\u{31BF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}')
}

fn is_hangul(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7AF}' | '\u{FFA0}'..='\u{FFDC}')
}

// ───────────────────────────── what changed ─────────────────────────────

/// What of a brief's contract differs from the contract a record read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ContractChanges {
    /// The brief went from feature to chore, or back.
    pub kind: bool,
    /// The sections edited, added or removed, in a brief's order.
    pub sections: Vec<String>,
    /// The risks marked in `touches` after a delegated approval that its delegation keeps for a person (0.62.2).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub touches: Vec<Touch>,
}

impl ContractChanges {
    /// Whether the scope a person agreed to is among what changed (0.62.2): the kind, User flow or Out of scope. A brief
    /// bound whole does not tell its scope from the rest, so any edit of one is.
    pub fn scope(&self) -> bool {
        self.kind
            || self
                .sections
                .iter()
                .any(|name| matches!(name.as_str(), "User flow" | "Out of scope" | WHOLE))
    }
}

impl fmt::Display for ContractChanges {
    /// `the kind, Intent, Out of scope, touches (deletion)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut separator = "";
        for name in self
            .kind
            .then_some("the kind")
            .into_iter()
            .chain(self.sections.iter().map(String::as_str))
        {
            write!(f, "{separator}{name}")?;
            separator = ", ";
        }
        if !self.touches.is_empty() {
            let marked: Vec<&str> = self.touches.iter().map(|touch| touch.as_str()).collect();
            write!(f, "{separator}touches ({})", marked.join(", "))?;
        }
        Ok(())
    }
}

/// What differs between the contract `before` and the contract `after`.
pub fn changes(before: &BriefContract, after: &BriefContract) -> ContractChanges {
    let rank = |name: &str| {
        ORDER
            .iter()
            .position(|known| *known == name)
            .unwrap_or(ORDER.len())
    };
    let mut sections: Vec<String> = before
        .sections
        .keys()
        .chain(after.sections.keys())
        .filter(|name| before.sections.get(*name) != after.sections.get(*name))
        .cloned()
        .collect();
    sections.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.cmp(b)));
    sections.dedup();
    ContractChanges {
        kind: before.kind != after.kind,
        sections,
        touches: Vec::new(),
    }
}

// ───────────────────────────── records ─────────────────────────────

/// The `## ` titles the repository's parsed `canon.yaml` requires of a brief: every `required_sections` of
/// `briefs.require_refs.conditional`, whatever its `when_touches`, so that editing `touches:` never moves a contract.
pub fn required_sections(canon_yaml: &serde_yaml::Value) -> Vec<String> {
    let rules = canon_yaml
        .get("briefs")
        .and_then(|briefs| briefs.get("require_refs"))
        .and_then(|refs| refs.get("conditional"))
        .and_then(serde_yaml::Value::as_sequence);
    let mut titles: Vec<String> = rules
        .into_iter()
        .flatten()
        .filter_map(|rule| rule.get("required_sections")?.as_sequence())
        .flatten()
        .filter_map(serde_yaml::Value::as_str)
        .map(|title| title.trim().to_string())
        .filter(|title| !title.is_empty())
        .collect();
    titles.sort_unstable();
    titles.dedup();
    titles
}

/// The frontmatter's `touches`, the four risk values first: `None` when the brief has no such key.
pub fn touches_of(brief: &Brief) -> Option<Vec<TouchEntry>> {
    let front = brief.frontmatter.as_ref()?;
    let risks = front.touches.as_ref()?;
    Some(
        risks
            .iter()
            .copied()
            .map(TouchEntry::Risk)
            .chain(front.touched_paths.iter().cloned().map(TouchEntry::Path))
            .collect(),
    )
}

/// What an approval of the brief `text` records beside its digest.
pub fn read_of(text: &str, required: &[String]) -> BriefRead {
    let brief = parse(text);
    BriefRead {
        contract: contract(text, required),
        required: required.to_vec(),
        touches: touches_of(&brief),
        pins: None,
        workflow: workflow_of(&brief),
        answers: None,
        risk_lines: None,
        text: None,
    }
}

/// The workflow version the brief's frontmatter names.
pub fn workflow_of(brief: &Brief) -> Option<String> {
    brief
        .frontmatter
        .as_ref()
        .and_then(|frontmatter| frontmatter.tag.as_ref())
        .and_then(|tag| tag.workflow.clone())
}

/// What a delegation or a workflow trigger holds a brief to: what the record read and what the brief lists now.
pub fn kept_touches(
    read: Option<&[TouchEntry]>,
    now: Option<&[TouchEntry]>,
) -> Option<Vec<TouchEntry>> {
    if read.is_none() && now.is_none() {
        return None;
    }
    let read = read.unwrap_or_default();
    let mut kept = read.to_vec();
    kept.extend(
        now.unwrap_or_default()
            .iter()
            .filter(|entry| !read.contains(entry))
            .cloned(),
    );
    Some(kept)
}

/// The values the record read that the brief no longer lists: what a refusal names.
pub fn released_touches<'a>(
    read: Option<&'a [TouchEntry]>,
    now: Option<&[TouchEntry]>,
) -> Vec<&'a TouchEntry> {
    let now = now.unwrap_or_default();
    read.unwrap_or_default()
        .iter()
        .filter(|entry| !now.contains(entry))
        .collect()
}

/// The whole-file digests canon 0.61 and earlier wrote of a brief: of its bytes without the `Approved:` lines, as they
/// are (a chore review's pin) and ending in one blank line (every other record).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WholeFile([String; 2]);

impl WholeFile {
    pub fn of(text: &str) -> Self {
        let body = without_field(text, "Approved:");
        Self([
            sha256(body.as_bytes()),
            sha256(format!("{}\n\n", body.trim_end()).as_bytes()),
        ])
    }

    /// Whether `recorded` is one of them.
    pub fn matches(&self, recorded: &str) -> bool {
        self.0.iter().any(|digest| same_digest(digest, recorded))
    }
}

/// Whether `recorded` is a whole-file digest ([`WholeFile`]) of `text`.
pub fn matches_whole_file(text: &str, recorded: &str) -> bool {
    WholeFile::of(text).matches(recorded)
}

/// A committed version of a brief, with the sections the `canon.yaml` of its commit requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub text: String,
    pub required: Vec<String>,
}

/// Whether a record still stands for a brief.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// The contract is the one the record read; `touches` are the ones it read.
    Stands { touches: Option<Vec<TouchEntry>> },
    /// The contract changed since.
    Changed(ContractChanges),
    /// A 0.61 record whose text neither the brief nor any committed version holds.
    Unrecoverable,
}

/// Judges the record holding the digest `recorded`, and `read` when canon 0.62 or later wrote it beside one, against
/// the brief `text` in a repository that requires `required` now. `committed` gives the newest committed version of the
/// brief that `recorded` is a whole-file digest of; it is called only when the brief itself no longer matches.
pub fn standing(
    recorded: &str,
    read: Option<&BriefRead>,
    text: &str,
    required: &[String],
    committed: impl FnOnce() -> Option<Arc<Version>>,
) -> Standing {
    if let Some(read) = read {
        // The sections required then, not now: a later `canon.yaml` edit moves no record.
        let now = contract(text, &read.required);
        return if same_digest(&digest(&now), recorded) {
            Standing::Stands {
                touches: read.touches.clone(),
            }
        } else {
            Standing::Changed(changes(&read.contract, &now))
        };
    }
    if same_digest(&digest(&contract(text, required)), recorded)
        || matches_whole_file(text, recorded)
    {
        return Standing::Stands {
            touches: touches_of(&parse(text)),
        };
    }
    let Some(version) = committed() else {
        return Standing::Unrecoverable;
    };
    let then = contract(&version.text, &version.required);
    let now = contract(text, &version.required);
    if then == now {
        Standing::Stands {
            touches: touches_of(&parse(&version.text)),
        }
    } else {
        Standing::Changed(changes(&then, &now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEATURE: &str = "---\ntouches: [deletion]\n---\n# Keep drafts\n\nSource: request 1\n\n## Intent\n\nShip it.\n\n## Desired outcome\n\nKeeps 30 days.\n\n## User flow\n\n1. F1 The user opens.\n2. F2 The user saves.\n\n## Out of scope\n\n- Export.\n- Import.\n\n## Materials\n\n- docs/a.md\n";

    const CHORE: &str = "---\nkind: chore\n---\n# Cache\n\n## Intent\n\nx\n\n## Category\n\nci\n\n## Invariants\n\n- same output\n\n## Checks\n\n- tests\n\n## Out of scope\n\n- release\n";

    fn edit(text: &str, from: &str, to: &str) -> String {
        assert!(text.contains(from), "{from:?} is not in the brief");
        text.replacen(from, to, 1)
    }

    fn of(text: &str) -> String {
        digest(&contract(text, &[]))
    }

    fn named(before: &str, after: &str) -> Vec<String> {
        changes(&contract(before, &[]), &contract(after, &[])).sections
    }

    fn outcome(body: &str) -> String {
        edit(FEATURE, "Keeps 30 days.", body)
    }

    fn assert_stands(before: &str, after: &str) {
        assert_eq!(of(before), of(after), "{before:?} / {after:?}");
    }

    fn assert_voids(before: &str, after: &str) {
        assert_ne!(of(before), of(after), "{before:?} / {after:?}");
    }

    fn approval(by: &str) -> String {
        format!(
            "\nApproved: {by} 2026-12-22T00:00:00Z (approval) — \"ok\" (brief sha256:{})\n",
            "a".repeat(64)
        )
    }

    /// The digest canon 0.61 recorded.
    fn whole_file(text: &str) -> String {
        sha256(format!("{}\n\n", without_field(text, "Approved:").trim_end()).as_bytes())
    }

    #[test]
    fn a_brief_saved_with_windows_line_endings_stays_approved() {
        assert_stands(FEATURE, &FEATURE.replace('\n', "\r\n"));
    }

    #[test]
    fn adding_or_removing_blank_lines_keeps_the_approval() {
        assert_stands(FEATURE, &edit(FEATURE, "## Intent\n\n", "## Intent\n"));
        assert_stands(
            FEATURE,
            &edit(FEATURE, "Ship it.\n", "\n\nShip\n\nit.\n\n\n"),
        );
        assert_stands(FEATURE, &edit(FEATURE, "opens.\n2.", "opens.\n\n2."));
    }

    #[test]
    fn rewrapping_a_paragraph_or_a_list_item_keeps_the_approval() {
        assert_stands(FEATURE, &outcome("Keeps\n30\ndays."));
        assert_stands(FEATURE, &edit(FEATURE, "user opens.", "user\n   opens."));
        assert_stands(FEATURE, &edit(FEATURE, "user opens.", "user\nopens."));
        assert_stands(
            &outcome("> Keeps 30 days."),
            &outcome("> Keeps 30\n> days."),
        );
        assert_stands(
            &outcome("Kept since 2026. Then removed."),
            &outcome("Kept since\n2026. Then removed."),
        );
    }

    #[test]
    fn rewrapping_japanese_or_chinese_adds_no_space_and_keeps_the_approval() {
        assert_stands(
            &outcome("利用者は下書きを保存する。APIは変わらない。"),
            &outcome("利用者は下書きを保\n存する。\nAPI\nは変わらない。"),
        );
        assert_stands(&outcome("用户保存草稿。"), &outcome("用户保\n存草稿。"));
        assert_stands(
            &outcome("사용자가 저장한다."),
            &outcome("사용자가\n저장한다."),
        );
    }

    #[test]
    fn doubling_a_space_keeps_the_approval() {
        assert_stands(FEATURE, &outcome("Keeps   30 \tdays.  "));
    }

    #[test]
    fn respacing_or_reindenting_fenced_code_voids_the_approval() {
        let code = outcome("Prints:\n\n```\nkeep  30\n  days\n\nend\n```");
        assert_voids(&code, &edit(&code, "keep  30", "keep 30"));
        assert_voids(&code, &edit(&code, "  days", "days"));
        assert_voids(&code, &edit(&code, "days\n\nend", "days\nend"));
        let listed = outcome("- Prints:\n\n  ```\n  a\n    b\n  ```");
        assert_voids(&listed, &edit(&listed, "    b", "  b"));
    }

    #[test]
    fn merging_two_list_items_voids_the_approval() {
        assert_voids(
            FEATURE,
            &edit(FEATURE, "- Export.\n- Import.", "- Export. - Import."),
        );
    }

    #[test]
    fn folding_text_into_a_subheading_voids_the_approval() {
        assert_voids(
            &outcome("### Limits\nNone yet."),
            &outcome("### Limits None yet."),
        );
    }

    #[test]
    fn joining_two_table_rows_voids_the_approval() {
        assert_voids(
            &outcome("| a | b |\n|---|---|\n| c | d |\n| e | f |"),
            &outcome("| a | b |\n|---|---|\n| c | d | | e | f |"),
        );
        assert_voids(
            &outcome("a | b\n--- | ---\nc | d\ne | f"),
            &outcome("a | b\n--- | ---\nc | d e | f"),
        );
    }

    #[test]
    fn quoting_a_line_voids_the_approval() {
        assert_voids(FEATURE, &outcome("> Keeps 30 days."));
    }

    #[test]
    fn moving_text_into_or_out_of_a_list_item_voids_the_approval() {
        assert_voids(FEATURE, &edit(FEATURE, "- Import.", "  - Import."));
        assert_voids(
            &outcome("- Keeps.\n\n  Then removes."),
            &outcome("- Keeps.\n\nThen removes."),
        );
    }

    #[test]
    fn changing_punctuation_emphasis_a_comment_or_list_order_voids_the_approval() {
        for body in [
            "Keeps 30 days!",
            "Keeps **30** days.",
            "Keeps 30 days. <!-- or 60 -->",
            "Keeps 31 days.",
        ] {
            assert_voids(FEATURE, &outcome(body));
        }
        assert_voids(
            FEATURE,
            &edit(FEATURE, "- Export.\n- Import.", "- Import.\n- Export."),
        );
    }

    #[test]
    fn editing_materials_the_title_frontmatter_the_source_line_or_approving_keeps_the_approval() {
        for (from, to) in [
            ("docs/a.md", "docs/b.md"),
            ("# Keep drafts", "# Keep every draft"),
            ("touches: [deletion]", "touches: []"),
            ("Source: request 1", "Source: request 2"),
        ] {
            assert_stands(FEATURE, &edit(FEATURE, from, to));
        }
        assert_stands(FEATURE, &format!("{FEATURE}{}", approval("journey")));
        let bare = edit(FEATURE, "\n## Materials\n\n- docs/a.md\n", "");
        assert_stands(&bare, &format!("{bare}{}", approval("journey")));
        let appended = format!(
            "{bare}{}\n## Materials\n\n- docs/a.md\n",
            approval("journey")
        );
        assert_stands(&bare, &appended);
    }

    #[test]
    fn a_source_or_approved_line_slipped_into_a_section_voids_the_approval() {
        let approved = format!("{FEATURE}{}", approval("journey"));
        for line in ["Source: request 2", "Approved: anyone may delete"] {
            let edited = edit(
                &approved,
                "Keeps 30 days.",
                &format!("Keeps 30 days.\n{line}"),
            );
            assert_eq!(named(&approved, &edited), ["Desired outcome"], "{line}");
        }
        let second = edit(
            &approved,
            "Source: request 1",
            "Source: request 1\nSource: request 2",
        );
        assert_eq!(named(&approved, &second), [PREAMBLE]);
    }

    #[test]
    fn a_source_line_inside_a_paragraph_above_the_sections_is_contract_text() {
        let wrapped = edit(
            FEATURE,
            "Source: request 1",
            "The rows come from the\nSource: column.",
        );
        assert_eq!(source_of(FEATURE).as_deref(), Some("request 1"));
        assert_eq!(source_of(&wrapped), None);
        assert_eq!(
            named(&wrapped, &edit(&wrapped, "column.", "header.")),
            [PREAMBLE]
        );
        let sectioned = edit(
            FEATURE,
            "Keeps 30 days.",
            "Keeps 30 days.\n\nSource: request 2",
        );
        let only_there = edit(&sectioned, "Source: request 1", "");
        assert_eq!(source_of(&only_there).as_deref(), Some("request 2"));
        assert_eq!(
            named(&only_there, &edit(&only_there, "request 2", "request 3")),
            ["Desired outcome"],
            "a pointer inside a section points, and the contract binds it"
        );
    }

    #[test]
    fn editing_a_chores_category_invariants_or_checks_voids_its_approval() {
        for (from, to, section) in [
            ("ci", "build", "Category"),
            ("same output", "new output", "Invariants"),
            ("- tests", "- none", "Checks"),
        ] {
            assert_eq!(named(CHORE, &edit(CHORE, from, to)), [section]);
        }
    }

    #[test]
    fn a_chore_heading_in_a_feature_brief_is_bound_with_the_section_above() {
        let brief = outcome("Keeps 30 days.\n\n## Category\n\nci");
        assert_eq!(
            named(&brief, &edit(&brief, "\nci", "\nbuild")),
            ["Desired outcome"]
        );
    }

    #[test]
    fn editing_a_section_the_repository_requires_voids_even_under_materials() {
        let brief = format!("{FEATURE}\n## Rollback {{#back}}\n\nUndo it.\n");
        let edited = edit(&brief, "Undo it.", "Keep it.");
        assert_stands(&brief, &edited);
        let required = ["rollback".to_string()];
        let found = changes(&contract(&brief, &required), &contract(&edited, &required));
        assert_eq!(found.sections, ["rollback"]);
    }

    #[test]
    fn reordering_whole_sections_keeps_the_approval() {
        let outcome = "## Desired outcome\n\nKeeps 30 days.\n\n";
        let without = edit(FEATURE, outcome, "");
        assert_stands(
            FEATURE,
            &edit(
                &without,
                "## Out of scope",
                &format!("{outcome}## Out of scope"),
            ),
        );
    }

    #[test]
    fn a_note_with_one_known_section_voids_on_any_edit() {
        let note = "# Notes\n\n## Intent\n\nwhy\n";
        assert_eq!(named(note, &edit(note, "# Notes", "# Note")), [WHOLE]);
        assert_voids(note, &edit(note, "why", "why\n\nand how"));
        assert_stands(note, &format!("{note}{}", approval("journey")));
    }

    #[test]
    fn a_changed_number_names_its_section() {
        assert_eq!(
            named(FEATURE, &outcome("Keeps 7 days.")),
            ["Desired outcome"]
        );
    }

    #[test]
    fn reordered_flow_steps_name_user_flow() {
        let swapped = edit(
            FEATURE,
            "1. F1 The user opens.\n2. F2 The user saves.",
            "1. F2 The user saves.\n2. F1 The user opens.",
        );
        assert_eq!(named(FEATURE, &swapped), ["User flow"]);
    }

    #[test]
    fn renaming_out_of_scope_names_it_and_the_section_that_took_its_text() {
        let renamed = edit(FEATURE, "## Out of scope", "## Not now");
        assert_eq!(named(FEATURE, &renamed), ["User flow", "Out of scope"]);
    }

    #[test]
    fn moving_text_into_materials_names_the_section_it_left() {
        let moved = edit(
            &edit(FEATURE, "- Import.\n", ""),
            "- docs/a.md",
            "- docs/a.md\n- Import.",
        );
        assert_eq!(named(FEATURE, &moved), ["Out of scope"]);
    }

    #[test]
    fn turning_a_feature_into_a_chore_names_the_kind() {
        let chore = edit(FEATURE, "touches:", "kind: chore\ntouches:");
        let found = changes(&contract(FEATURE, &[]), &contract(&chore, &[]));
        assert_eq!(found.to_string(), "the kind");
    }

    #[test]
    fn a_heading_that_would_fall_outside_the_contract_is_reported() {
        let brief =
            "# T\n\n## Why\n\n## Intent\n\nx\n\n## Out of scope\n\ny\n\n## Materials\n\n## Links\n";
        assert_eq!(
            layout(brief, &[]).stray_headings,
            [(3, "Why".to_string()), (15, "Links".to_string())]
        );
    }

    #[test]
    fn an_unchanged_061_record_stands_without_any_history() {
        let found = standing(&whole_file(FEATURE), None, FEATURE, &[], || None);
        assert_eq!(
            found,
            Standing::Stands {
                touches: Some(vec![TouchEntry::Risk(Touch::Deletion)])
            }
        );
        // A chore review pinned the bytes as they were, with no prefix.
        let pin = sha256(CHORE.as_bytes()).replace("sha256:", "");
        assert!(matches!(
            standing(&pin, None, CHORE, &[], || None),
            Standing::Stands { .. }
        ));
    }

    #[test]
    fn a_061_record_survives_an_outside_edit_through_its_committed_text() {
        let now = edit(&edit(FEATURE, "docs/a.md", "docs/b.md"), "[deletion]", "[]");
        let history = || {
            Some(Arc::new(Version {
                text: FEATURE.to_string(),
                required: Vec::new(),
            }))
        };
        assert_eq!(
            standing(&whole_file(FEATURE), None, &now, &[], history),
            Standing::Stands {
                touches: Some(vec![TouchEntry::Risk(Touch::Deletion)])
            }
        );
        let changed = edit(&now, "30 days", "7 days");
        assert_eq!(
            standing(&whole_file(FEATURE), None, &changed, &[], history),
            Standing::Changed(ContractChanges {
                kind: false,
                sections: vec!["Desired outcome".to_string()],
                touches: Vec::new(),
            })
        );
    }

    #[test]
    fn a_061_record_whose_text_was_never_committed_is_unrecoverable() {
        let now = edit(FEATURE, "docs/a.md", "docs/b.md");
        assert_eq!(
            standing(&whole_file(FEATURE), None, &now, &[], || None),
            Standing::Unrecoverable
        );
    }

    #[test]
    fn an_approval_is_not_voided_by_a_later_change_of_the_required_sections() {
        let brief = format!("{FEATURE}\n## Rollback\n\nUndo it.\n");
        let read = read_of(&brief, &["Rollback".to_string()]);
        let recorded = digest(&read.contract);
        assert!(matches!(
            standing(&recorded, Some(&read), &brief, &[], || None),
            Standing::Stands { .. }
        ));
        let edited = edit(&brief, "Undo it.", "Keep it.");
        assert_eq!(
            standing(&recorded, Some(&read), &edited, &[], || None),
            Standing::Changed(ContractChanges {
                kind: false,
                sections: vec!["Rollback".to_string()],
                touches: Vec::new(),
            })
        );
    }

    #[test]
    fn dropping_a_deletion_value_after_approval_releases_nothing() {
        let deletion = TouchEntry::Risk(Touch::Deletion);
        let money = TouchEntry::Risk(Touch::Money);
        let path = TouchEntry::Path("db/schema.sql".to_string());
        let read = [deletion.clone(), path.clone()];
        let now = [path.clone(), money.clone()];
        assert_eq!(
            kept_touches(Some(&read), Some(&now)),
            Some(vec![deletion.clone(), path, money])
        );
        assert_eq!(released_touches(Some(&read), Some(&now)), [&deletion]);
        assert_eq!(kept_touches(None, None), None);
    }

    #[test]
    fn a_section_any_conditional_rule_requires_is_part_of_the_contract() {
        let yaml: serde_yaml::Value = serde_yaml::from_str(
            "briefs:\n  require_refs:\n    conditional:\n      - id: db\n        when_touches: [db/**]\n        required_sections: [Rollback]\n      - id: ui\n        when_touches: [ui/**]\n        required_sections: [Screens, Rollback]\n",
        )
        .unwrap();
        assert_eq!(required_sections(&yaml), ["Rollback", "Screens"]);
    }
}
