//! The prose rules of one section: its blocks and sentences, the rules' scope, the length budgets and the language tally.

use crate::brief_check::Hit;
use crate::brief_check::structure::{Out, Section, excerpt};
use crate::brief_check::wording::{
    JaStyle, asides, ja_ending, ja_style_findings, phrase_hits, sentence_hits,
};
use crate::brief_template::Role;
use crate::language::{Resolved, Shipped, Tally};

/// `prose.parenthetical` fires on a section with at least
/// [`PAREN_MIN`] asides and more than [`PAREN_PER_1000`] of them per
/// 1000 characters of its text.
const PAREN_MIN: usize = 3;
const PAREN_PER_1000: usize = 4;
/// An aside of this many characters or fewer with no space (`(F1)`,
/// `(30초)`, `(ms)`) is a label, not an aside.
pub(crate) const PAREN_LABEL_CHARS: usize = 6;

/// `prose.length` budgets, in characters of a section's text (headings,
/// comments, code fences and `Source:`/`Approved:` lines excluded):
/// `(section key, ko, en)`; `ja` counts characters and reads the `ko` column. A Korean character carries about twice what
/// an English one does, so the Korean budgets are about half. They sit a
/// little above the longest good fixture section and well below what the
/// private briefs measure (intent 600-1100, detail 2300-7600, total
/// 2100-13300 characters).
const LENGTH_BUDGETS: [(&str, usize, usize); 11] = [
    ("intent", 400, 700),
    ("outcome", 500, 900),
    ("flow", 800, 1500),
    ("detail", 2500, 3500),
    ("acceptance", 1000, 1800),
    ("questions", 800, 1200),
    ("invariants", 800, 1500),
    ("checks", 800, 1500),
    ("problem", 500, 900),
    ("fix", 800, 1500),
    ("verification", 800, 1500),
];
/// `prose.length`'s budget for the sum of every section, `(ko, en)`; `ja` reads the `ko` number.
const TOTAL_BUDGET: (usize, usize) = (4000, 6000);

/// Sentence length above which `prose.sentence-length` fires: words for
/// `en`, characters for `ko` and `ja`.
const EN_SENTENCE_WORDS: usize = 30;
const KO_SENTENCE_CHARS: usize = 80;
const JA_SENTENCE_CHARS: usize = 100;
/// Sentences per paragraph above which `prose.paragraph-length` fires.
const PARAGRAPH_SENTENCES: usize = 5;

/// A run of text a prose rule reads: one paragraph or one list item, with
/// the line each character offset falls on.
pub(crate) struct Block {
    text: String,
    starts: Vec<(usize, usize)>,
    /// The block is one list item (a fragment is allowed there).
    item: bool,
}

impl Block {
    fn line_at(&self, offset: usize) -> usize {
        self.starts
            .iter()
            .rev()
            .find(|(start, _)| *start <= offset)
            .map_or(1, |(_, line)| *line)
    }
}

pub(crate) fn is_list_item(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("- ")
        || t.starts_with("* ")
        || t.chars().take_while(char::is_ascii_digit).count() > 0 && {
            let digits = t.chars().take_while(char::is_ascii_digit).count();
            t[digits..].starts_with(". ") || t[digits..].starts_with(") ")
        }
}

pub(crate) fn strip_list_marker(text: &str) -> &str {
    let t = text.trim_start();
    if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return rest;
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0
        && let Some(rest) = t[digits..]
            .strip_prefix(". ")
            .or_else(|| t[digits..].strip_prefix(") "))
    {
        return rest;
    }
    t
}

pub(crate) fn blocks(section: &Section) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut current: Option<Block> = None;
    let mut heading_seen = false;
    for line in &section.lines {
        let trimmed = line.text.trim();
        if crate::language::is_meta_line(trimmed) {
            out.extend(current.take());
            continue;
        }
        if trimmed.is_empty() {
            out.extend(current.take());
            continue;
        }
        // A markdown table row is not a sentence: tables are left out of
        // every sentence, paragraph, aside and ending measurement. Their cell
        // text is read by the token rules only (`table_cells`) and counted by
        // `prose.length`.
        if trimmed.starts_with('|') {
            out.extend(current.take());
            continue;
        }
        if trimmed.starts_with('#') {
            if heading_seen {
                out.extend(current.take());
            }
            heading_seen = true;
            continue;
        }
        let item = is_list_item(&line.text);
        if item {
            out.extend(current.take());
        }
        let content = strip_list_marker(&line.text).trim();
        let block = current.get_or_insert_with(|| Block {
            text: String::new(),
            starts: Vec::new(),
            item,
        });
        if !block.text.is_empty() {
            block.text.push(' ');
        }
        block.starts.push((block.text.len(), line.no));
        block.text.push_str(content);
    }
    out.extend(current.take());
    out
}

/// Bytes after a full-width sentence end that stay with that sentence: more
/// full-width stops, closing quotes and brackets, and the closing `**` / `==`
/// of a key sentence.
fn closers_len(rest: &str) -> usize {
    let quotes: usize = rest
        .chars()
        .take_while(|c| {
            matches!(
                c,
                '。' | '！' | '？' | '」' | '』' | '）' | ')' | '"' | '\'' | '”' | '’'
            )
        })
        .map(char::len_utf8)
        .sum();
    let tail = &rest[quotes..];
    let stars = tail.bytes().take_while(|b| *b == b'*').count();
    if stars == 0 {
        return quotes;
    }
    let eqs = tail[stars..].bytes().take_while(|b| *b == b'=').count();
    let closes = eqs > 0 || tail[stars..].chars().next().is_none_or(char::is_whitespace);
    quotes + if closes { stars + eqs } else { 0 }
}

/// The sentences of `text` with their byte offsets. `.`, `!` and `?` end one
/// when whitespace or a closing mark follows; `。`, `！` and `？` end one
/// whatever follows, since Japanese writes the next sentence with no space.
pub(crate) fn sentences(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (i, &(at, c)) in chars.iter().enumerate() {
        if at < start {
            continue;
        }
        let mut end = at + c.len_utf8();
        match c {
            '。' | '！' | '？' => end += closers_len(&text[end..]),
            '.' | '!' | '?' => {
                let after = chars.get(i + 1).map(|&(_, n)| n);
                if !after
                    .is_none_or(|n| n.is_whitespace() || matches!(n, '"' | '\'' | ')' | '*' | '='))
                {
                    continue;
                }
            }
            _ => continue,
        }
        let sentence = text[start..end].trim();
        if !sentence.is_empty() {
            out.push((
                start + (text[start..end].len() - text[start..end].trim_start().len()),
                sentence,
            ));
        }
        start = end;
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        out.push((
            start + (text[start..].len() - text[start..].trim_start().len()),
            tail,
        ));
    }
    out
}

/// Sentence text as the phrase lists read it: emphasis marks and inline
/// code dropped.
pub(crate) fn plain(sentence: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for c in sentence.chars() {
        match c {
            '`' => in_code = !in_code,
            _ if in_code => {}
            '*' | '=' => {}
            _ => out.push(c),
        }
    }
    out.trim().to_string()
}

pub(crate) fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
}

/// How much of the prose rules a section gets (0.26 D2): the phrase
/// lists and the new rules read normative sections, `intent` and
/// question sections; length, paragraph and key-sentence rules read
/// normative sections only; a decision note is judged in normative and
/// `intent` text, not in a question.
#[derive(Clone, Copy)]
pub(crate) struct Scope {
    pub(crate) structure: bool,
    pub(crate) history: bool,
}

pub(crate) fn scope_of(section: &Section) -> Option<Scope> {
    match (section.role, section.key.as_str()) {
        (Role::Normative, _) => Some(Scope {
            structure: true,
            history: true,
        }),
        (_, "intent" | "problem") => Some(Scope {
            structure: false,
            history: true,
        }),
        (Role::Question, _) => Some(Scope {
            structure: false,
            history: false,
        }),
        _ => None,
    }
}

/// The matched values of a finding, at most three, then a count.
pub(crate) fn listed(values: &[String]) -> String {
    let shown: Vec<String> = values.iter().take(3).map(|v| format!("`{v}`")).collect();
    match values.len() - shown.len() {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// `prose.parenthetical` over one section's blocks.
fn parentheticals(out: &mut Out, section: &Section, blocks: &[Block]) {
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut chars = 0;
    for block in blocks {
        chars += block.text.chars().count();
        found.extend(
            asides(&block.text)
                .into_iter()
                .map(|(at, inner)| (block.line_at(at), inner)),
        );
    }
    let n = found.len();
    if n >= PAREN_MIN && n * 1000 > PAREN_PER_1000 * chars {
        out.push(
            "prose.parenthetical",
            Some(&section.key),
            found[0].0,
            excerpt(&format!("({})", found[0].1)),
            format!("{n} asides in {chars} characters; threshold more than {PAREN_PER_1000} per 1000 characters and at least {PAREN_MIN}; make an aside its own sentence or cut it"),
        );
        if let Some(finding) = out.findings.last_mut() {
            finding.matched = Some(format!("({})", found[0].1));
        }
    }
}

/// The characters of a section's text `prose.length` measures.
fn text_chars(section: &Section) -> usize {
    section
        .body()
        .iter()
        .filter(|l| !crate::language::is_meta_line(&l.text))
        .map(|l| l.text.trim().chars().count())
        .sum()
}

/// `prose.length`: each judged section against its budget, then the sum.
pub(crate) fn lengths(out: &mut Out, secs: &[&Section], resolved: &Resolved) {
    let pick = |shipped: Shipped, (ko, en): (usize, usize)| {
        if matches!(shipped, Shipped::Ko | Shipped::Ja) {
            ko
        } else {
            en
        }
    };
    let mut total = 0;
    for section in secs {
        let chars = text_chars(section);
        total += chars;
        let Some(shipped) =
            crate::language::section_language(resolved, &section_tally(section)).prose_rules()
        else {
            continue;
        };
        let Some(&(_, ko, en)) = LENGTH_BUDGETS
            .iter()
            .find(|(key, _, _)| *key == section.key)
        else {
            continue;
        };
        let budget = pick(shipped, (ko, en));
        if chars > budget {
            let first = section.body().first().map_or(section.marker_line, |l| l.no);
            out.push("prose.length", Some(&section.key), first, format!("{chars} characters"), format!("{chars} characters; budget {budget} for `{}`; keep what states a condition, an action, a result or a number", section.key));
        }
    }
    if let Some(shipped) = resolved.language.prose_rules() {
        let budget = pick(shipped, TOTAL_BUDGET);
        if total > budget {
            out.push("prose.length", None, 1, format!("{total} characters in all sections"), format!("{total} characters; budget {budget} for the whole brief; waive it with section key `brief`"));
        }
    }
}

/// Prose rules over one judged section, in `shipped`, the language of
/// its own text.
pub(crate) fn prose(out: &mut Out, section: &Section, shipped: Shipped, scope: Scope) {
    let key = Some(section.key.as_str());
    let body = section.body();
    if body.is_empty() {
        return;
    }
    let blocks = blocks(section);
    let mut ja_styles: Vec<(usize, String, JaStyle, String)> = Vec::new();
    for block in &blocks {
        let all = sentences(&block.text);
        for (offset, sentence) in &all {
            let line = block.line_at(*offset);
            for (rule, phrase) in phrase_hits(shipped, sentence) {
                let hint = format!(
                    "matched `{phrase}`; say what the system does or the user sees instead"
                );
                out.push_hit(
                    Hit {
                        rule,
                        matched: phrase,
                        hint,
                    },
                    key,
                    line,
                    excerpt(sentence),
                );
            }
            for hit in sentence_hits(shipped, sentence, block.item, scope) {
                out.push_hit(hit, key, line, excerpt(sentence));
            }
            if shipped == Shipped::Ja
                && let Some((style, ending)) = ja_ending(sentence)
            {
                ja_styles.push((line, excerpt(sentence), style, ending));
            }
            if !scope.structure {
                continue;
            }
            // A flow step is three clauses by design ("sees → does →
            // becomes"), so each clause is measured on its own.
            let longest = sentence
                .split('→')
                .map(|clause| match shipped {
                    Shipped::En => words(clause).count(),
                    Shipped::Ko | Shipped::Ja => plain(clause).chars().count(),
                })
                .max()
                .unwrap_or(0);
            let (threshold, unit) = match shipped {
                Shipped::En => (EN_SENTENCE_WORDS, "words"),
                Shipped::Ko => (KO_SENTENCE_CHARS, "characters"),
                Shipped::Ja => (JA_SENTENCE_CHARS, "characters"),
            };
            if longest > threshold {
                out.push(
                    "prose.sentence-length",
                    key,
                    line,
                    excerpt(sentence),
                    format!("{longest} {unit}; threshold {threshold}"),
                );
            }
        }
        if scope.structure && all.len() > PARAGRAPH_SENTENCES {
            out.push(
                "prose.paragraph-length",
                key,
                block.line_at(0),
                excerpt(&block.text),
                format!("{} sentences; threshold {PARAGRAPH_SENTENCES}", all.len()),
            );
        }
    }
    ja_style_findings(out, key, ja_styles);
    // Table cells: the token rules read them, the sentence rules do not.
    for (line, cell) in table_cells(section) {
        let mut hits: Vec<Hit> = phrase_hits(shipped, &cell)
            .into_iter()
            .filter(|(rule, _)| *rule == "prose.ai-vocabulary")
            .map(|(rule, phrase)| Hit {
                rule,
                hint: format!(
                    "matched `{phrase}`; say what the system does or the user sees instead"
                ),
                matched: phrase,
            })
            .collect();
        hits.extend(
            sentence_hits(shipped, &cell, true, scope)
                .into_iter()
                .filter(|hit| hit.rule != "prose.ko-ending"),
        );
        for hit in hits {
            out.push_hit(hit, key, line, excerpt(&cell));
        }
    }
    parentheticals(out, section, &blocks);
    if !scope.structure {
        return;
    }
    let marked: usize = body.iter().map(|l| l.text.matches("==**").count()).sum();
    if marked != 1 {
        let line = body[0].no;
        let (excerpt_text, hint) = if marked == 0 {
            (
                "no key sentence".to_string(),
                "mark the one sentence a reader must not miss as `==**…**==`".to_string(),
            )
        } else {
            (
                format!("{marked} key sentences"),
                "keep one `==**…**==` per normative section".to_string(),
            )
        };
        out.push("prose.key-sentence", key, line, excerpt_text, hint);
    }
}

/// The cells of the markdown table rows of `section` with their lines,
/// separator rows (`|---|:-:|`) left out.
fn table_cells(section: &Section) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for line in &section.lines {
        let t = line.text.trim();
        if !t.starts_with('|')
            || t.trim_matches(|c: char| matches!(c, '|' | '-' | ':' | ' '))
                .is_empty()
        {
            continue;
        }
        out.extend(
            t.split('|')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(|c| (line.no, c.to_string())),
        );
    }
    out
}

/// Counts the prose letters of `section`'s lines.
pub(crate) fn section_tally(section: &Section) -> Tally {
    let mut tally = Tally::default();
    for line in &section.lines {
        tally.add_line(&line.text);
    }
    tally
}

/// The prose letters of a whole brief, for [`crate::language::resolve`].
pub fn prose_tally(text: &str) -> Tally {
    let mut tally = Tally::default();
    for line in canon_ingest::brief::parse(text).lines {
        tally.add_line(&line.text);
    }
    tally
}

#[cfg(test)]
mod tests {
    use super::*;
    use canon_ingest::brief::Line;

    #[test]
    fn a_full_width_stop_ends_a_sentence_whatever_follows() {
        let split = |t: &str| {
            sentences(t)
                .into_iter()
                .map(|(_, s)| s.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            split("保存する。結果を表示する！本当ですか？はい。"),
            ["保存する。", "結果を表示する！", "本当ですか？", "はい。"]
        );
        assert_eq!(
            split("「保存する。」次へ進む。"),
            ["「保存する。」", "次へ進む。"]
        );
        assert_eq!(
            split("==**保存する。**==次へ。"),
            ["==**保存する。**==", "次へ。"]
        );
        // The ASCII stops still need whitespace or a closing mark after them.
        assert_eq!(
            split("a.b is a path. Next one."),
            ["a.b is a path.", "Next one."]
        );
    }

    #[test]
    fn the_scope_of_a_section_follows_its_role_and_key() {
        let line = Line {
            no: 1,
            text: String::new(),
        };
        let section = |key: &str, role| Section {
            key: key.to_string(),
            role,
            marker_line: 1,
            lines: vec![&line],
        };
        let scope = |s: &Section| scope_of(s).map(|s| (s.structure, s.history));
        assert_eq!(
            scope(&section("detail", Role::Normative)),
            Some((true, true))
        );
        assert_eq!(
            scope(&section("intent", Role::Context)),
            Some((false, true))
        );
        assert_eq!(
            scope(&section("questions", Role::Question)),
            Some((false, false))
        );
        assert_eq!(scope(&section("out-of-scope", Role::Context)), None);
        assert_eq!(scope(&section("category", Role::Context)), None);
    }
}
