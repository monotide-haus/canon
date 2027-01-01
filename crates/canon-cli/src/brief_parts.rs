//! What canon tells of a brief and judges nothing by: the replaced decisions that name no record, and what the brief of a
//! hand-over lacks. Headings are found in English and, beside it, in the language of the repository.

use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;

use canon_ingest::brief::{Line, body_lines, parse};
use regex::Regex;

use crate::language::{Language, Shipped};

/// A heading in the languages canon ships.
struct Title {
    en: &'static str,
    ko: &'static str,
    ja: &'static str,
}

/// The section of the decisions a change replaces.
const REPLACED: Title = Title {
    en: "Decisions this replaces",
    ko: "대신하는 결정",
    ja: "置き換える決定",
};

/// What a brief only refers to.
const REFERENCES: Title = Title {
    en: "References",
    ko: "참고",
    ja: "参照",
};

/// What the brief of a hand-over is looked through for.
const HAND_OVER: [Title; 4] = [
    Title {
        en: "Next",
        ko: "다음",
        ja: "次",
    },
    Title {
        en: "Facts",
        ko: "사실",
        ja: "事実",
    },
    Title {
        en: "Changes",
        ko: "변경",
        ja: "変更",
    },
    REFERENCES,
];

/// The label of a line that writes down an option that was set aside.
const SET_ASIDE: Title = Title {
    en: "Rejected",
    ko: "버린 안",
    ja: "却下案",
};

static RECORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(crate::arg_rules::DECISION).expect("the pattern of a decision's reference compiles")
});

impl Title {
    fn is(&self, name: &str, language: &Language) -> bool {
        name == self.en
            || match language.shipped() {
                Some(Shipped::Ko) => name == self.ko,
                Some(Shipped::Ja) => name == self.ja,
                _ => false,
            }
    }

    /// Whether `name` is the title in any language canon ships.
    fn is_any(&self, name: &str) -> bool {
        name == self.en || name == self.ko || name == self.ja
    }
}

/// The language whose headings are looked for in `text`, a brief of the repository at `repo`, beside the English ones. A
/// `language:` that cannot be used leaves the English ones alone: what canon only tells of a brief fails no command.
pub(crate) fn language_of(repo: &Path, text: &str) -> Language {
    crate::language::for_brief(repo, text)
        .map_or_else(|_| Language::unset(), |resolved| resolved.language)
}

/// The level and the title of a heading line.
fn heading(line: &str) -> Option<(usize, &str)> {
    let marked = line.trim_start_matches(' ');
    let rest = marked.trim_start_matches('#');
    let level = marked.len() - rest.len();
    if line.len() - marked.len() > 3 || !(1..=6).contains(&level) {
        return None;
    }
    let title = rest.strip_prefix([' ', '\t'])?.trim();
    Some((level, title.trim_end_matches('#').trim_end()))
}

/// The lines below each heading `title`, up to the next heading that is not under it.
fn sections<'l>(
    lines: &'l [Line],
    title: &'l Title,
    language: &'l Language,
) -> impl Iterator<Item = Range<usize>> + 'l {
    sections_where(lines, |name| title.is(name, language))
}

/// What stands under each heading of `lines` whose title `is_wanted`.
fn sections_where<'l>(
    lines: &'l [Line],
    is_wanted: impl Fn(&str) -> bool + 'l,
) -> impl Iterator<Item = Range<usize>> + 'l {
    lines.iter().enumerate().filter_map(move |(at, line)| {
        let (level, name) = heading(&line.text)?;
        is_wanted(name).then(|| {
            let below = &lines[at + 1..];
            let length = below
                .iter()
                .position(|line| heading(&line.text).is_some_and(|(other, _)| other <= level));
            at + 1..at + 1 + length.unwrap_or(below.len())
        })
    })
}

/// A line of `Decisions this replaces` that does not read `<record>: <the answer then>`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unrecorded {
    /// Where it begins in the brief.
    pub(crate) line: usize,
    /// The line, those that go on with it joined to it, without its list marker.
    pub(crate) text: String,
}

/// One entry of the section while its lines are read.
struct Entry {
    found: Unrecorded,
    indent: usize,
    is_listed: bool,
}

/// The entry behind a list marker.
fn listed(line: &str) -> Option<&str> {
    if let Some(rest) = line.strip_prefix(['-', '*', '+']) {
        return rest.strip_prefix(' ');
    }
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    if rest.len() == line.len() {
        return None;
    }
    rest.strip_prefix(['.', ')'])?.strip_prefix(' ')
}

/// The record a line names, without the marks around it.
fn bare(record: &str) -> &str {
    let record = record.trim().trim_matches(['*', '`']);
    let linked = record
        .starts_with('[')
        .then(|| record.strip_suffix(')')?.split_once("]("))
        .flatten()
        .map(|(_, address)| address);
    if let Some(address) = linked {
        return address;
    }
    match record.strip_prefix('<').and_then(|r| r.strip_suffix('>')) {
        Some(address) if address.contains("://") => address,
        _ => record,
    }
}

/// Whether `entry` names a record, read as `items replace --decision` reads one, and says something after its colon.
fn is_recorded(entry: &str) -> bool {
    let colon = entry.char_indices().find(|(at, c)| {
        *c == '：'
            || (*c == ':'
                && entry[at + 1..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace))
    });
    colon.is_some_and(|(at, c)| {
        let answer = entry[at + c.len_utf8()..]
            .trim_matches(|c: char| c.is_whitespace() || c == '*' || c == '`');
        let record = bare(&entry[..at]);
        !answer.is_empty()
            && RECORD.is_match(record)
            && crate::items::say::check_decision(Some(record)).is_ok()
    })
}

/// The lines of `Decisions this replaces` in `text` that name no record, or nothing after the colon.
pub(crate) fn unrecorded(text: &str, language: &Language) -> Vec<Unrecorded> {
    let lines = parse(text).lines;
    let mut found = Vec::new();
    for section in sections(&lines, &REPLACED, language) {
        let mut entries: Vec<Entry> = Vec::new();
        let mut is_open = false;
        for line in &lines[section] {
            let text = line.text.trim_start();
            if text.is_empty()
                || heading(&line.text).is_some()
                || crate::language::is_meta_line(text.trim_end())
            {
                is_open = false;
                continue;
            }
            let indent = line.text.len() - text.len();
            let item = listed(text);
            match entries.last_mut() {
                // a line with a marker of its own begins an entry, however deep it stands
                Some(entry)
                    if is_open && item.is_none() && (entry.is_listed || indent > entry.indent) =>
                {
                    entry.found.text.push(' ');
                    entry.found.text.push_str(text.trim_end());
                }
                _ => {
                    entries.push(Entry {
                        found: Unrecorded {
                            line: line.no,
                            text: item.unwrap_or(text).trim().to_string(),
                        },
                        indent,
                        is_listed: item.is_some(),
                    });
                    is_open = true;
                }
            }
        }
        let mut entries = entries.into_iter().peekable();
        while let Some(entry) = entries.next() {
            let text = &entry.found.text;
            // a bullet that ends in a colon, over bullets below it, is their heading
            let is_heading = entry.is_listed
                && text.trim_end_matches(['*', '`']).ends_with([':', '：'])
                && entries
                    .peek()
                    .is_some_and(|below| below.is_listed && below.indent > entry.indent);
            if !is_heading && !is_recorded(text) && !crate::brief_check::is_none_answer(text) {
                found.push(entry.found);
            }
        }
    }
    found
}

/// An option the brief sets aside.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetAside {
    /// Where it begins in the brief.
    pub(crate) line: usize,
    /// What it says after its label, the lines that go on with it joined to it.
    pub(crate) said: String,
}

/// What `line` says after the label of an option that was set aside; `None` for a line with another label or none.
fn after_label<'l>(line: &'l str, language: &Language) -> Option<&'l str> {
    let marks = |c: char| c.is_whitespace() || c == '*' || c == '_';
    let line = listed(line).unwrap_or(line).trim_start_matches(marks);
    let (label, said) = line.split_once([':', '：'])?;
    SET_ASIDE
        .is(label.trim_end_matches(marks), language)
        .then(|| said.trim_matches(marks))
}

/// Whether `line` goes on with the text above it: it is no blank, heading, list item, table row or labelled line.
fn goes_on(line: &str, language: &Language) -> bool {
    let text = line.trim();
    !text.is_empty()
        && !text.starts_with(['|', '>'])
        && heading(line).is_none()
        && listed(text).is_none()
        && !crate::language::is_meta_line(text)
        && after_label(text, language).is_none()
}

/// The column `indent`, spaces and tabs, reaches.
fn column(indent: &str) -> usize {
    indent.chars().fold(0, |column, c| {
        if c == '\t' {
            column / 4 * 4 + 4
        } else {
            column + 1
        }
    })
}

/// Blanks the lines no option is read from: those of `Decisions this replaces`, which a rule of its own reads, and those
/// of indented code.
fn blank_unread(lines: &mut [Line], language: &Language) {
    let replaced: Vec<Range<usize>> = sections(lines, &REPLACED, language).collect();
    for at in replaced.into_iter().flatten() {
        lines[at].text.clear();
    }
    // The column the open list item holds its blocks at, and whether a code block may begin here.
    let (mut held, mut may_begin) = (0, true);
    for line in lines {
        let text = line.text.trim_start();
        if text.is_empty() {
            may_begin = true;
            continue;
        }
        if heading(&line.text).is_some() {
            (held, may_begin) = (0, true);
            continue;
        }
        let indent = column(&line.text[..line.text.len() - text.len()]);
        if may_begin && indent >= held + 4 {
            line.text.clear();
            continue;
        }
        if let Some(item) = listed(text) {
            held = indent + text.len() - item.len();
        } else if may_begin {
            held = held.min(indent);
        }
        may_begin = false;
    }
}

/// The options `text` sets aside, by the label of their line: `Rejected:` in every language, and the one of `language`
/// beside it. A label with nothing after it over a list sets aside each item of the list. Code and `Decisions this
/// replaces` are not read.
pub(crate) fn set_aside(text: &str, language: &Language) -> Vec<SetAside> {
    let mut lines = parse(text).lines;
    blank_unread(&mut lines, language);
    let depth = |line: &str| line.len() - line.trim_start().len();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        let marked = line.text.trim_start();
        let Some(said) = after_label(marked, language) else {
            continue;
        };
        let mut entry = SetAside {
            line: line.no,
            said: said.to_string(),
        };
        while let Some(next) = lines.get(at).filter(|next| goes_on(&next.text, language)) {
            entry.said.push(' ');
            entry.said.push_str(next.text.trim());
            at += 1;
        }
        if !entry.said.is_empty() {
            found.push(entry);
            continue;
        }
        // The items of a list below the label: deeper than a label that is an item itself, at its depth or deeper else.
        let least = depth(&line.text) + usize::from(listed(marked).is_some());
        let mut items: Vec<SetAside> = Vec::new();
        let mut after_blank = false;
        while let Some(next) = lines.get(at) {
            let text = next.text.trim();
            if text.is_empty() {
                after_blank = true;
                at += 1;
                continue;
            }
            match listed(text) {
                Some(item)
                    if depth(&next.text) >= least && after_label(item, language).is_none() =>
                {
                    items.push(SetAside {
                        line: next.no,
                        said: item.trim().to_string(),
                    });
                }
                // right below an item a line goes on with it, indented or not
                None if (!after_blank || depth(&next.text) > least)
                    && goes_on(&next.text, language) =>
                {
                    let Some(last) = items.last_mut() else { break };
                    last.said.push(' ');
                    last.said.push_str(text);
                }
                _ => break,
            }
            after_blank = false;
            at += 1;
        }
        if items.is_empty() {
            found.push(entry);
        } else {
            found.append(&mut items);
        }
    }
    found
}

/// Says of each of `lines`, a line number and an excerpt, that the brief `brief` shows no record for it.
pub(crate) fn warn_unrecorded<'l>(brief: &str, lines: impl IntoIterator<Item = (usize, &'l str)>) {
    for (line, excerpt) in lines {
        crate::json_out::warn(
            "BRIEF_REPLACED_UNRECORDED",
            format!(
                "{brief} line {line} replaces a decision and does not say `<record>: <the answer then>`: {excerpt}"
            ),
        );
    }
}

/// The front-matter members of `text`.
fn front_matter(text: &str) -> serde_yaml::Mapping {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return serde_yaml::Mapping::new();
    }
    let mut yaml = String::new();
    for line in lines {
        if line.trim_end() == "---" {
            return serde_yaml::from_str(&yaml).unwrap_or_default();
        }
        yaml.push_str(line);
        yaml.push('\n');
    }
    serde_yaml::Mapping::new()
}

fn is_filled(value: &serde_yaml::Value) -> bool {
    match value {
        serde_yaml::Value::Null => false,
        serde_yaml::Value::String(text) => !text.trim().is_empty(),
        serde_yaml::Value::Sequence(members) => !members.is_empty(),
        serde_yaml::Value::Mapping(members) => !members.is_empty(),
        _ => true,
    }
}

/// `text` of a brief or a draft without what it only refers to: what stands under a `References` heading and the
/// `references` member of its front matter, in any language canon ships, so that no setting has to be read.
pub(crate) fn without_references(text: &str) -> String {
    // the headings are read with fenced code blank, what stands under them with it
    let shape = parse(text).lines;
    let referred: Vec<Range<usize>> =
        sections_where(&shape, |name| REFERENCES.is_any(name)).collect();
    let mut kept = String::new();
    for (at, line) in body_lines(text).iter().enumerate() {
        if !referred.iter().any(|section| section.contains(&at)) {
            kept.push_str(&line.text);
            kept.push('\n');
        }
    }
    for (key, value) in &front_matter(text) {
        let is_reference = key
            .as_str()
            .is_some_and(|key| REFERENCES.is_any(key) || key.eq_ignore_ascii_case(REFERENCES.en));
        if !is_reference && let Ok(said) = serde_yaml::to_string(value) {
            kept.push_str(&said);
        }
    }
    kept
}

/// Which of `Next`, `Facts`, `Changes` and `References` the brief `text` has neither as a heading with something under it
/// nor as a filled front-matter member.
pub(crate) fn missing_of_hand_over(text: &str, language: &Language) -> Vec<&'static str> {
    let members = front_matter(text);
    // the headings are read with fenced code blank, what stands under them with it
    let shape = parse(text).lines;
    let whole = body_lines(text);
    HAND_OVER
        .iter()
        .filter(|title| {
            let has_member = members.iter().any(|(key, value)| {
                key.as_str().is_some_and(|key| {
                    title.is(key, language) || key.eq_ignore_ascii_case(title.en)
                }) && is_filled(value)
            });
            !has_member
                && !sections(&shape, title, language).any(|section| {
                    section.into_iter().any(|at| {
                        heading(&shape[at].text).is_none()
                            && whole
                                .get(at)
                                .is_some_and(|line| !line.text.trim().is_empty())
                    })
                })
        })
        .map(|title| title.en)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn language(tag: &str) -> Language {
        Language::parse(tag).unwrap()
    }

    #[test]
    fn a_replaced_decision_needs_a_record_and_an_answer() {
        let brief = "# T\n\n## Intent\n\nx\n\n### Decisions this replaces\n\n\
- decision:77: we kept the host\n\
- `#412`: no\n\
- acme/shop#9: refused,\n  for the cost\n\
- [the ticket](https://example.com/t/1): yes\n\
- 3f2a91bc: it stays\n\
- evidence:run-1: it failed\n\
- the separate git host, from the earlier changes\n\
- #5:\n\
- decision:reference: said\n\
1. canon-0-51-remote-mode: a change is no record\n\
\nNone.\n\n## Out of scope\n\n- no record here either\n";
        let found: Vec<usize> = unrecorded(brief, &language("en"))
            .iter()
            .map(|entry| entry.line)
            .collect();
        assert_eq!(found, [16, 17, 18, 19]);
        let approved =
            "## Decisions this replaces\n\n- #1: kept\n\nApproved: ada 2026-12-26 — \"yes\"\n";
        assert_eq!(unrecorded(approved, &language("en")), []);
    }

    #[test]
    fn a_nested_bullet_is_an_entry_and_a_bullet_over_others_is_their_heading() {
        let brief = "## Decisions this replaces\n\n\
- #1: kept\n  - the separate host, from the earlier changes\n\
- From the earlier changes:\n\n  - #2: no\n  - the copy in each checkout\n\
- #3:\n";
        let found: Vec<(usize, String)> = unrecorded(brief, &language("en"))
            .into_iter()
            .map(|entry| (entry.line, entry.text))
            .collect();
        assert_eq!(
            found,
            [
                (4, "the separate host, from the earlier changes".to_string()),
                (8, "the copy in each checkout".to_string()),
                (9, "#3:".to_string()),
            ]
        );
    }

    #[test]
    fn the_heading_is_found_in_the_language_of_the_repository() {
        let brief = "## 대신하는 결정\n\n- 따로 두기로 했던 것\n";
        assert_eq!(unrecorded(brief, &language("ko")).len(), 1);
        assert_eq!(unrecorded(brief, &language("en")), []);
    }

    #[test]
    fn a_hand_over_brief_lacks_what_is_neither_a_filled_heading_nor_a_member() {
        let all = ["Next", "Facts", "Changes", "References"];
        let en = language("en");
        assert_eq!(missing_of_hand_over("go on", &en), all);
        let brief = "---\nfacts: [one]\nreferences: []\n---\n## Next\n\n```sh\n# run it\n```\n\n## Changes\n\n<!-- none yet -->\n\n### Code\n\n## References\n";
        assert_eq!(missing_of_hand_over(brief, &en), ["Changes", "References"]);
        let ko = "## 다음\n\n하나\n## 사실\n\n둘\n## 변경\n\n셋\n## 참고\n\n넷\n";
        assert_eq!(missing_of_hand_over(ko, &language("ko")), [""; 0]);
        assert_eq!(missing_of_hand_over(ko, &en), all);
    }

    #[test]
    fn what_a_brief_only_refers_to_is_left_out_in_every_language() {
        let brief = "---\nfacts: [a/b#1]\nreferences: [a/b#2]\n---\n## Next\n\na/b#3\n\n## References\n\na/b#4\n\n### more\n\na/b#5\n\n## 참고\n\na/b#6\n\n## Facts\n\n```sh\n## References\n```\n\na/b#7\n";
        let kept = without_references(brief);
        let named: Vec<u32> = (1..=7)
            .filter(|number| kept.contains(&format!("a/b#{number}")))
            .collect();
        assert_eq!(named, [1, 3, 7]);
    }
}
