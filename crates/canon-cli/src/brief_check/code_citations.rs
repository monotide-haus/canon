//! `prose.code-citation`: the file names, line numbers and code identifiers a draft names across its contract,
//! header (`#` title, `Source:` line) and `## Materials`.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

use canon_ingest::brief::Brief;
use canon_ingest::contract;
use canon_ingest::contract::Layout;
use canon_ingest::markdown::fence_of;
use canon_model::files::brief::{CHORE_SECTIONS, FEATURE_SECTIONS, FIX_SECTIONS, MATERIALS};
use canon_model::paths;

use crate::brief_check::prose::{is_list_item, listed};
use crate::brief_check::structure::{Out, excerpt};
use crate::brief_check::{CODE_CITATION_RULE, Hit, rule_names};

/// Programming-language extensions: a path with a directory and one of these is source code, which no `User names:`
/// line lists. Data files, such as an exported report, are not.
const PROGRAM_EXTENSIONS: [&str; 21] = [
    "rs", "ts", "tsx", "js", "jsx", "mjs", "py", "go", "java", "kt", "swift", "rb", "php", "c",
    "h", "cc", "cpp", "cs", "sql", "sh", "vue",
];

/// Documentation file extensions allowed in reference zones (`Source:` line and `## Materials`) when cited without
/// a line number (design chapters, research reports, external plans).
const DOC_EXTENSIONS: [&str; 5] = ["md", "mdx", "rst", "adoc", "txt"];

/// The start of the line that lists the names the user types or reads.
const USER_NAMES: &str = "User names:";

// ───────────────────────────── code citations ─────────────────────────────

/// One name of a brief's text that reads as code.
struct Name {
    /// As written, without the punctuation around it; a call is `name()`.
    shown: String,
    /// Where `shown` starts without a non-Latin stem: `결제.csv` passes when it or `.csv` does.
    tail: usize,
    /// It carries a line number.
    numbered: bool,
    /// It is a path with a directory and a programming-language extension.
    source: bool,
    /// It is a documentation file path (e.g. `docs/system/12-ports.md#section` or pinned `@sha#anchor`) with no line number.
    doc_path: bool,
    /// It is a repository issue/PR reference (`owner/repo#123`), allowed in reference zones.
    repo_ref: bool,
}

impl Name {
    /// Whether the brief may write it: canon's own, governance IDs (`dir_…`), documentation links in reference zones
    /// (`Source:` / `## Materials`), or names listed in `allowed`. A line number cites code whatever the name, and no
    /// list takes a source path.
    fn passes(&self, allowed: &BTreeSet<String>, in_reference: bool) -> bool {
        if self.numbered {
            return false;
        }
        let tail = &self.shown[self.tail..];
        if is_canon_name(tail) || is_governance_id(tail) {
            return true;
        }
        if in_reference && (self.doc_path || (!self.source && self.repo_ref)) {
            return true;
        }
        !self.source && (allowed.contains(&self.shown) || allowed.contains(tail))
    }
}

/// `prose.code-citation` over every part of `layout` (contract sections, header `#` title and `Source:` line, and
/// `## Materials`): one finding per line, naming what it cites. Canon's own `Approved:` line is skipped.
pub(crate) fn code_citations(out: &mut Out, text: &str, brief: &Brief, layout: &Layout) {
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let bound = || layout.parts.iter().filter(|part| part.bound);
    // One line lists the names; a second one is text like any other. `brief` blanks comments and code blocks, so a
    // line quoted in either lists nothing.
    let listing = bound()
        .filter(|part| part.name != contract::PREAMBLE)
        .flat_map(|part| part.lines.clone())
        .find(|&index| {
            brief
                .lines
                .get(index)
                .is_some_and(|line| line.text.trim_start().starts_with(USER_NAMES))
        });
    let allowed: BTreeSet<String> = listing.map_or_default(|index| {
        let mut names = Vec::new();
        scan_names(lines[index], true, &mut names);
        names.into_iter().map(|name| name.shown).collect()
    });
    let outside = [layout.approval_line];
    for part in &layout.parts {
        let section = section_key(&part.name);
        let part_is_reference = !part.bound;
        for (index, mut names) in names_by_line(&lines, part.lines.clone(), &outside, listing) {
            scan_line_number_refs(lines[index], &mut names);
            let in_reference = part_is_reference || layout.source_line == Some(index);
            let mut cited: Vec<String> = Vec::new();
            for name in names {
                if !name.passes(&allowed, in_reference) && !cited.contains(&name.shown) {
                    cited.push(name.shown);
                }
            }
            if cited.is_empty() {
                continue;
            }
            let hint = if in_reference {
                format!(
                    "matched {}; omit code files, functions, line numbers and table or code identifiers even in `Source:` and `## Materials`; cite design documents by chapter or section anchor (`path.md#section`), research reports, tickets or directives without line numbers",
                    listed(&cited)
                )
            } else {
                format!(
                    "matched {}; a brief describes behavior: say what the user sees, and put design chapters or research reports (without code names or line numbers) on the `Source:` line or in `## Materials`. A name the user types or reads passes when the one `User names:` line of a contract section lists it, never a path with a line number or with a directory and a source extension",
                    listed(&cited)
                )
            };
            out.push_hit(
                Hit {
                    rule: CODE_CITATION_RULE,
                    matched: cited.join(", "),
                    hint,
                },
                section,
                index + 1,
                excerpt(lines[index]),
            );
        }
    }
}

/// The section key a finding in the part `name` carries: canon's own for its headings (`materials` for `## Materials`),
/// the title of a section the repository requires, none for the text above the first section.
fn section_key(name: &str) -> Option<&str> {
    if name == contract::PREAMBLE {
        return None;
    }
    if name == MATERIALS.heading {
        return Some(MATERIALS.key);
    }
    Some(
        FEATURE_SECTIONS
            .iter()
            .chain(CHORE_SECTIONS.iter())
            .chain(FIX_SECTIONS.iter())
            .find(|def| def.heading == name)
            .map_or(name, |def| def.key),
    )
}

/// The names of each line of `lines[range]`, by line index, the lines of `outside` not read. Code blocks and the
/// `listing` line are read as code; the rest a paragraph at a time, since a code span may wrap.
fn names_by_line(
    lines: &[&str],
    range: Range<usize>,
    outside: &[Option<usize>],
    listing: Option<usize>,
) -> BTreeMap<usize, Vec<Name>> {
    let mut found: BTreeMap<usize, Vec<Name>> = BTreeMap::new();
    let mut fence: Option<(char, usize)> = None;
    let mut paragraph = range.start..range.start;
    for index in range {
        let line = lines[index];
        // A fence may sit in a list item or a quote.
        let bare = line.trim_start_matches([' ', '\t', '>']);
        let mark = fence_of(bare);
        let fenced = fence.is_some() || mark.is_some();
        match (fence, mark) {
            (Some((open, run)), Some((ch, len, true))) if ch == open && len >= run => fence = None,
            (None, Some((ch, len, _))) => fence = Some((ch, len)),
            _ => {}
        }
        let skipped = outside.contains(&Some(index));
        if fenced || skipped || listing == Some(index) {
            paragraph_names(lines, paragraph, &mut found);
            paragraph = index + 1..index + 1;
            if !skipped {
                scan_names(line, true, found.entry(index).or_default());
            }
            continue;
        }
        // A code span never crosses a blank line, a heading, a table row or the start of a list item.
        if bare.is_empty() || bare.starts_with(['#', '|']) || is_list_item(bare) {
            paragraph_names(lines, paragraph, &mut found);
            paragraph = index..index;
        }
        paragraph.end = index + 1;
    }
    paragraph_names(lines, paragraph, &mut found);
    found
}

/// [`scan_names`] over the paragraph `lines[range]`: its code spans as code, the rest as plain text.
fn paragraph_names(lines: &[&str], range: Range<usize>, found: &mut BTreeMap<usize, Vec<Name>>) {
    if range.is_empty() {
        return;
    }
    let mut line = range.start;
    let text = lines[range].join("\n");
    for (code, segment) in code_spans(&text) {
        for (nth, piece) in segment.split('\n').enumerate() {
            if nth > 0 {
                line += 1;
            }
            scan_names(piece, code, found.entry(line).or_default());
        }
    }
}

/// `text` cut into its inline code spans (`true`) and what is between them: a run of backticks closes at the next run
/// as long, and one that never closes is text.
fn code_spans(text: &str) -> Vec<(bool, &str)> {
    let run_at = |at: usize| text[at..].len() - text[at..].trim_start_matches('`').len();
    let mut out = Vec::new();
    let (mut plain, mut at) = (0, 0);
    while let Some(open) = text[at..].find('`').map(|i| at + i) {
        let run = run_at(open);
        let body = open + run;
        let mut search = body;
        at = body;
        while let Some(close) = text[search..].find('`').map(|i| search + i) {
            let len = run_at(close);
            if len == run {
                out.push((false, &text[plain..open]));
                out.push((true, &text[body..close]));
                at = close + len;
                plain = at;
                break;
            }
            search = close + len;
        }
    }
    out.push((false, &text[plain..]));
    out
}

/// The names of one piece of a line that read as code; in `code` (a code span or a code block) a camel-case name and a
/// path of one directory count too.
fn scan_names(text: &str, code: bool, found: &mut Vec<Name>) {
    let mut text = without_urls(text);
    if !code && text.contains("\\_") {
        text = Cow::Owned(text.replace("\\_", "_"));
    }
    let text = take_calls(text, code, found);
    let mut at = 0;
    for piece in text.split_inclusive(ends_name) {
        let token = piece.strip_suffix(ends_name).unwrap_or(piece);
        found.extend(name_of(&text[..at], token, code));
        at += piece.len();
    }
}

fn ends_name(c: char) -> bool {
    !c.is_ascii() || c.is_ascii_whitespace() || "\"'`,;|[]{}()=!?".contains(c)
}

/// `text` with each `scheme://…` blanked: a URL is not a citation.
fn without_urls(text: &str) -> Cow<'_, str> {
    if !text.contains("://") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let start = rest[..at]
            .char_indices()
            .rfind(|(_, c)| !(c.is_ascii_alphanumeric() || "+.-".contains(*c)))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let end = rest[at..]
            .find(|c: char| !c.is_ascii() || c.is_ascii_whitespace() || ")]>\"'`".contains(c))
            .map_or(rest.len(), |i| at + i);
        out.push_str(&rest[..start]);
        out.push(' ');
        rest = &rest[end..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Pushes each call (`f()`, `Store.open(path)`) onto `found` as `name()` and blanks its name, so that only what is in
/// the parentheses is read again.
fn take_calls<'t>(text: Cow<'t, str>, code: bool, found: &mut Vec<Name>) -> Cow<'t, str> {
    let mut taken = Vec::new();
    for (open, _) in text.match_indices('(') {
        let head = &text[..open];
        let start = head
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_alphanumeric() || "_.:-<>$#@".contains(*c))
            .last()
            .map_or(open, |(i, _)| i);
        let name = head[start..]
            .trim_start_matches(|c: char| !(c.is_ascii_alphanumeric() || "_$.".contains(c)));
        if !name.bytes().any(|b| b.is_ascii_alphabetic()) {
            continue;
        }
        if arguments(&text[open..]).is_some_and(|args| is_call(name, args, code)) {
            found.push(Name {
                shown: format!("{name}()"),
                tail: 0,
                numbered: false,
                source: false,
                doc_path: false,
                repo_ref: false,
            });
            taken.push(open - name.len()..open);
        }
    }
    if taken.is_empty() {
        return text;
    }
    let mut out = text.into_owned();
    for range in taken {
        let width = range.len();
        out.replace_range(range, &" ".repeat(width));
    }
    Cow::Owned(out)
}

/// What stands between the `(` that `text` starts with and the `)` that closes it.
fn arguments(text: &str) -> Option<&str> {
    let mut depth = 0usize;
    for (at, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[1..at]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether `name(args)` is a call: `f()` always, a plural (`file(s)`) never. In plain text the name and what is in the
/// parentheses must both read as code, so `API(v2)` is an aside.
fn is_call(name: &str, args: &str, code: bool) -> bool {
    if args.is_empty() {
        return true;
    }
    if matches!(args, "s" | "es" | "ren") {
        return false;
    }
    code || args.is_ascii()
        // Every space follows a comma: `save(user, id)`, not `below(see above)`.
        && !args
            .as_bytes()
            .windows(2)
            .any(|w| w[1] == b' ' && !matches!(w[0], b',' | b' '))
        && (name.starts_with(|c: char| c.is_ascii_lowercase())
            || name.contains(['_', '.'])
            || name.contains("::")
            || name.contains("->")
            || has_hump(name.as_bytes()))
}

/// The name `token` is when it reads as code; `before` is the text ahead of it on its line.
fn name_of(before: &str, token: &str, code: bool) -> Option<Name> {
    let trimmed = token
        .trim_start_matches(['<', '>', '*', '-', ':', '&', '^', '#', '+'])
        .trim_end_matches(['<', '>', '*', '-', ':', '&', '.', '#', '+', '~']);
    // `~~struck~~` is markup; `~/` starts a path.
    let mut name = trimmed.strip_prefix("~~").unwrap_or(trimmed);
    // In plain text `_word_` is emphasis.
    while !code && name.len() > 2 && name.starts_with('_') && name.ends_with('_') {
        name = &name[1..name.len() - 1];
    }
    let (path, numbered) = without_line_number(name);
    let repo_ref = !numbered && is_repo_issue_ref(path);
    // `docs/a.md#part` is the file `docs/a.md`.
    let path = path
        .split_once('#')
        .filter(|(head, _)| !head.is_empty())
        .map_or(path, |(head, _)| head);
    if !path.bytes().any(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let slashes = path.matches('/').count();
    // A single `dir/name` in plain text is `and/or`; a leading `/` is a route the user sees.
    let is_path = ["./", "../", "~/"]
        .iter()
        .any(|p| path.len() > p.len() && path.starts_with(p))
        || (numbered && slashes > 0)
        || (slashes >= 2 && !path.starts_with('/'))
        || (code && slashes == 1 && !path.starts_with('/') && !path.ends_with('/'));
    let cites = is_path
        || is_dotted(path, code)
        || path.contains('_')
        || path.contains("::")
        || path.contains("->")
        || (code
            && path
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|word| has_hump(word.as_bytes())));
    if !cites {
        return None;
    }
    let doc_path = !numbered
        && !path.contains("::")
        && !path.contains("->")
        && has_extension(path, &DOC_EXTENSIONS);
    let source = slashes > 0 && has_extension(path, &PROGRAM_EXTENSIONS);
    // A file name in another script keeps its stem: `결제.csv` is listed whole.
    let stem = if token.starts_with('.') {
        before
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_alphanumeric() || matches!(c, '_' | '-'))
            .last()
            .map_or("", |(i, _)| &before[i..])
    } else {
        ""
    };
    Some(Name {
        shown: format!("{stem}{name}"),
        tail: stem.len(),
        numbered,
        source,
        doc_path,
        repo_ref,
    })
}

/// Whether `path` (after stripping any trailing `@<7..=40 hex>` commit pin) ends with one of `exts`.
fn has_extension(path: &str, exts: &[&str]) -> bool {
    strip_commit_pin(path)
        .rsplit_once('.')
        .is_some_and(|(_, ext)| exts.iter().any(|known| ext.eq_ignore_ascii_case(known)))
}

/// Strips a trailing `@<7..=40 hex>` commit pin from a design path (`docs/design/x.md@a1b2c3d` -> `docs/design/x.md`).
fn strip_commit_pin(path: &str) -> &str {
    match path.rsplit_once('@') {
        Some((head, rev))
            if !head.is_empty()
                && (7..=40).contains(&rev.len())
                && rev.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            head
        }
        _ => path,
    }
}

/// Whether `name` is a GitHub-style repository issue/PR reference (`owner/repo#123`).
/// Rejects file paths whose trailing segment carries a known source or documentation extension (e.g. `src/blocks.ts#42`).
fn is_repo_issue_ref(name: &str) -> bool {
    let Some((repo, num)) = name.split_once('#') else {
        return false;
    };
    let Some((owner, slug)) = repo.split_once('/') else {
        return false;
    };
    if slug.contains('/')
        || owner.is_empty()
        || slug.is_empty()
        || num.is_empty()
        || !num.bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    if has_extension(repo, &PROGRAM_EXTENSIONS) || has_extension(repo, &DOC_EXTENSIONS) {
        return false;
    }
    owner
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Governance/directive/handoff/chain IDs (`dir_<hex>`, `hof_<alnum>`, `chn_<alnum>`) that carry underscores
/// but are not code identifiers or table names.
fn is_governance_id(name: &str) -> bool {
    if let Some(rest) = name.strip_prefix("dir_") {
        return (6..=64).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'));
    }
    if let Some(rest) = name
        .strip_prefix("hof_")
        .or_else(|| name.strip_prefix("chn_"))
    {
        return (6..=32).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase());
    }
    false
}

/// Detects space-separated line-number citations after a file/document name (e.g. `02-architecture.md 984행`,
/// `02-architecture.md 10-20줄`, `docs/a.md line 42`, `docs/a.md lines 10-20`, `docs/a.md L42`) as well as
/// standalone `#L10` / `L10-L20` ranges.
fn scan_line_number_refs(line: &str, found: &mut Vec<Name>) {
    let cleaned = without_urls(line);
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    for (idx, &raw) in words.iter().enumerate() {
        let token = trim_ref_punct(raw);
        if is_standalone_line_range(token) {
            found.push(Name {
                shown: token.to_string(),
                tail: 0,
                numbered: true,
                source: false,
                doc_path: false,
                repo_ref: false,
            });
            continue;
        }
        let file_token = strip_trailing_non_ascii(token);
        if !looks_like_file_token(file_token) {
            continue;
        }
        let Some(&next_raw) = words.get(idx + 1) else {
            continue;
        };
        let next = trim_ref_punct(next_raw);
        if let Some(num_ref) = korean_line_ref(next).or_else(|| uppercase_l_ref(next)) {
            found.push(Name {
                shown: format!("{file_token} {num_ref}"),
                tail: 0,
                numbered: true,
                source: false,
                doc_path: false,
                repo_ref: false,
            });
            continue;
        }
        if (next.eq_ignore_ascii_case("line") || next.eq_ignore_ascii_case("lines"))
            && let Some(&after_raw) = words.get(idx + 2)
        {
            let after = trim_ref_punct(after_raw);
            if is_digit_range(after) {
                found.push(Name {
                    shown: format!("{file_token} {next} {after}"),
                    tail: 0,
                    numbered: true,
                    source: false,
                    doc_path: false,
                    repo_ref: false,
                });
            }
        }
    }
}

fn trim_ref_punct(s: &str) -> &str {
    let s = s.rsplit_once("](").map_or(s, |(_, target)| target);
    s.trim_matches(|c: char| {
        matches!(
            c,
            '`' | '(' | ')' | '[' | ']' | ',' | ';' | ':' | '|' | '"' | '\''
        )
    })
}

fn strip_trailing_non_ascii(s: &str) -> &str {
    s.trim_end_matches(|c: char| !c.is_ascii())
}

fn looks_like_file_token(token: &str) -> bool {
    let base = token.split_once('#').map_or(token, |(head, _)| head);
    let base = strip_commit_pin(base);
    base.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && !ext.is_empty()
            && ext.len() <= 8
            && ext.bytes().all(|b| b.is_ascii_alphanumeric())
            && ext.bytes().any(|b| b.is_ascii_alphabetic())
    })
}

fn is_digit_range(s: &str) -> bool {
    if s.is_empty() || !s.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut parts = s.split(['-', '~', '\u{2013}']);
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    if parts.next().is_some() {
        return false;
    }
    !first.is_empty()
        && first.bytes().all(|b| b.is_ascii_digit())
        && second.is_none_or(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()))
}

fn korean_line_ref(s: &str) -> Option<&str> {
    for suffix in ["행", "줄"] {
        if let Some(pos) = s.find(suffix) {
            let head = &s[..pos];
            if is_digit_range(head) {
                return Some(&s[..pos + suffix.len()]);
            }
        }
    }
    None
}

fn uppercase_l_ref(s: &str) -> Option<&str> {
    let rest = s
        .strip_prefix("#L")
        .or_else(|| s.strip_prefix("#l"))
        .or_else(|| s.strip_prefix('L'))?;
    if rest.is_empty() || !rest.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut parts = rest.split(['-', '~', '\u{2013}']);
    let first = parts.next()?;
    let second = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let ok_first = !first.is_empty() && first.bytes().all(|b| b.is_ascii_digit());
    let ok_second = second.is_none_or(|part| {
        let part = part
            .strip_prefix('L')
            .or_else(|| part.strip_prefix('l'))
            .unwrap_or(part);
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())
    });
    (ok_first && ok_second).then_some(s)
}

fn is_standalone_line_range(s: &str) -> bool {
    if let Some(rest) = s.strip_prefix("#L").or_else(|| s.strip_prefix("#l")) {
        return rest.bytes().next().is_some_and(|b| b.is_ascii_digit())
            && uppercase_l_ref(s).is_some();
    }
    if let Some(rest) = s.strip_prefix('L')
        && let Some((a, b)) = rest
            .split_once('-')
            .or_else(|| rest.split_once('~'))
            .or_else(|| rest.split_once('\u{2013}'))
    {
        let b = b
            .strip_prefix('L')
            .or_else(|| b.strip_prefix('l'))
            .unwrap_or(b);
        return !a.is_empty()
            && !b.is_empty()
            && a.bytes().all(|c| c.is_ascii_digit())
            && b.bytes().all(|c| c.is_ascii_digit());
    }
    false
}

/// `name` without the line number it ends in (`:42`, `:3-9`, `:3:7`, `#L10`, `#l10`), and whether it had one.
fn without_line_number(mut name: &str) -> (&str, bool) {
    let is_number = |tail: &str| {
        tail.starts_with(|c: char| c.is_ascii_digit())
            && tail
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '-' | '~' | '\u{2013}' | 'L' | 'l'))
    };
    let mut numbered = false;
    while let Some((head, _)) = [":", "#L", "#l"].iter().find_map(|mark| {
        name.rsplit_once(*mark)
            .filter(|(head, tail)| !head.is_empty() && is_number(tail))
    }) {
        name = head;
        numbered = true;
    }
    (name, numbered)
}

/// Whether a `.` of `name` joins two parts of a name (`obj.member`, `.env`, `report.csv`). In plain text a run of
/// single letters (`e.g`, `U.S`) is an abbreviation.
fn is_dotted(name: &str, code: bool) -> bool {
    let bytes = name.as_bytes();
    let joins = bytes.iter().enumerate().any(|(at, b)| {
        if *b != b'.'
            || !bytes
                .get(at + 1)
                .is_some_and(|next| next.is_ascii_alphabetic() || *next == b'_')
        {
            return false;
        }
        let head = &bytes[..at];
        match head.last() {
            // A name that starts with its dot, or a glob before it.
            None | Some(b'/' | b'*' | b')' | b'>') => true,
            // `v2.user` joins names, `2.x` is a version.
            Some(_) => head
                .iter()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                .any(u8::is_ascii_alphabetic),
        }
    });
    joins && (code || name.split('.').any(|part| part.len() > 1))
}

/// A camelCase or PascalCase hump (lower, Upper, lower): `holdTimer`,
/// `SeatHold`. A lowercase start needs two lowercase letters before the
/// hump, so `iPhone` and `eBay` are names; `macOS` and `iOS` have no hump.
fn has_hump(b: &[u8]) -> bool {
    (1..b.len().saturating_sub(1)).any(|i| {
        b[i - 1].is_ascii_lowercase()
            && b[i].is_ascii_uppercase()
            && b[i + 1].is_ascii_lowercase()
            && (b[0].is_ascii_uppercase() || i >= 2)
    })
}

/// canon's own names, which a brief writes without listing them: its file names, the settings keys of the files it
/// reads, its command options, error and warning codes, and rule ids. Read from the tables the commands are built
/// from.
static CANON_NAMES: LazyLock<HashSet<String>> = LazyLock::new(canon_names);

fn is_canon_name(name: &str) -> bool {
    let name = name.strip_prefix("./").unwrap_or(name);
    // Everything canon writes lives under its directory.
    name.strip_prefix(paths::CANON_DIR)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        || CANON_NAMES.contains(name)
}

fn canon_names() -> HashSet<String> {
    let mut names = HashSet::new();
    // The constants that name a file, and the three files no constant names.
    for path in [
        paths::POLICY_FILE,
        paths::POLICY_APPROVAL_FILE,
        paths::REPORT_FILE,
        paths::PROGRESS_DB_FILE,
        paths::ACCESS_AUDIT_FILE,
        paths::INDEX_FILE,
        canon_vocab::manifest::project::PROJECT_YAML_RELATIVE_PATH,
        crate::authors::FILE,
        crate::approval_relay::FILE,
        "canon.yaml",
        "brief.md",
        "tasks.md",
    ] {
        names.insert(path.to_string());
        if let Some((_, name)) = path.rsplit_once('/') {
            names.insert(name.to_string());
        }
    }
    for &file in canon_model::schema_export::FILE_SCHEMA_NAMES {
        names.insert(file.to_string());
        let schema = canon_model::schema_export::file_schema(file)
            .and_then(|schema| serde_json::to_value(schema).ok());
        if let Some(schema) = schema {
            settings_keys(&schema, &schema, 0, &mut Vec::new(), &mut names);
        }
    }
    for code in crate::cli_error::all_codes() {
        names.insert(code.code.to_string());
        names.extend(code.reasons.iter().map(|r| r.reason.to_string()));
    }
    names.extend(
        crate::cli_error::all_warnings()
            .iter()
            .map(|warning| warning.code.to_string()),
    );
    names.extend(rule_names().map(str::to_string));
    option_names(&crate::cli::command(), &mut names);
    names
}

/// Adds every key below `node` of the schema `root`, spelled from each level of its `path` down
/// (`briefs.require_refs`, `require_refs`).
fn settings_keys<'s>(
    root: &'s serde_json::Value,
    node: &'s serde_json::Value,
    depth: usize,
    path: &mut Vec<&'s str>,
    names: &mut HashSet<String>,
) {
    // A definition may hold itself.
    if depth > 24 {
        return;
    }
    let definition = node
        .get("$ref")
        .and_then(serde_json::Value::as_str)
        .and_then(|reference| root.pointer(reference.strip_prefix('#')?));
    for child in definition
        .into_iter()
        .chain(node.get("items"))
        .chain(node.get("additionalProperties"))
        .chain(
            ["anyOf", "oneOf", "allOf"]
                .iter()
                .filter_map(|key| node.get(*key).and_then(serde_json::Value::as_array))
                .flatten(),
        )
    {
        settings_keys(root, child, depth + 1, path, names);
    }
    let properties = node
        .get("properties")
        .and_then(serde_json::Value::as_object);
    for (key, value) in properties.into_iter().flatten() {
        path.push(key);
        names.extend((0..path.len()).map(|from| path[from..].join(".")));
        settings_keys(root, value, depth + 1, path, names);
        path.pop();
    }
}

/// Adds how `command` and its subcommands spell an option beside its flag: the `--input` key, the value's name in the
/// help and the values it takes.
fn option_names(command: &clap::Command, names: &mut HashSet<String>) {
    for arg in command.get_arguments() {
        names.extend(arg.get_long().map(atip::id::camel_case));
        names.extend(
            arg.get_value_names()
                .into_iter()
                .flatten()
                .map(ToString::to_string),
        );
        names.extend(
            arg.get_possible_values()
                .iter()
                .map(|value| value.get_name().to_string()),
        );
    }
    for subcommand in command.get_subcommands() {
        option_names(subcommand, names);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a line of plain text cites with no name listed.
    fn cited(s: &str) -> Vec<String> {
        let mut names: Vec<Name> = names_by_line(&[s], 0..1, &[], None)
            .into_values()
            .flatten()
            .collect();
        scan_line_number_refs(s, &mut names);
        names
            .into_iter()
            .filter(|name| !name.passes(&BTreeSet::new(), false))
            .map(|name| name.shown)
            .collect()
    }

    fn cited_in_reference(s: &str) -> Vec<String> {
        let mut names: Vec<Name> = names_by_line(&[s], 0..1, &[], None)
            .into_values()
            .flatten()
            .collect();
        scan_line_number_refs(s, &mut names);
        names
            .into_iter()
            .filter(|name| !name.passes(&BTreeSet::new(), true))
            .map(|name| name.shown)
            .collect()
    }

    #[test]
    fn reference_zones_allow_doc_chapters_and_governance_ids_but_block_code_and_line_numbers() {
        for ok in [
            "Source: [Revoking a connection](docs/system/12-ports.md#dock-revoke), [Schedule ledger](docs/system/21-ui.md#schedule-ledger).",
            "Source: docs/design/x.md@a1b2c3d#layer, directive `dir_a1b2c3d4e5f6`, GT-100, DOC-001#R1, MEM-2026-001.",
            "- 결정 규칙: `nas:storage/projects/example/rule.md` 1~5절.",
            "- [Errors](../../../docs/design.md#errors) 및 decision 1159(a), `acme/widget#123`.",
            "- 대체 결정: `.canon/changes/example-intake/brief.md`의 D1.",
            "- 최대 2줄 표시, 표의 1행에 배치.",
        ] {
            assert!(
                cited_in_reference(ok).is_empty(),
                "{ok}: {:?}",
                cited_in_reference(ok)
            );
        }
        assert_eq!(
            cited_in_reference("- `docs/system/12-ports.md:1741`"),
            ["docs/system/12-ports.md:1741"]
        );
        assert_eq!(
            cited_in_reference("- `.canon/changes/example-intake/brief.md:121`"),
            [".canon/changes/example-intake/brief.md:121"]
        );
        assert_eq!(
            cited_in_reference("| decision 1159(a), 02-architecture.md 984행 |"),
            ["02-architecture.md 984행"]
        );
        assert_eq!(
            cited_in_reference("- `02-architecture.md` 1012행의 설정 표"),
            ["02-architecture.md 1012행"]
        );
        assert_eq!(
            cited_in_reference("- 02-architecture.md: 984행"),
            ["02-architecture.md 984행"]
        );
        assert_eq!(
            cited_in_reference("- [설계](docs/a.md): 984행"),
            ["docs/a.md 984행"]
        );
        assert_eq!(
            cited_in_reference("- 02-architecture.md의 984행"),
            ["02-architecture.md 984행"]
        );
        assert_eq!(
            cited_in_reference("- 02-architecture.md lines 10\u{2013}20"),
            ["02-architecture.md lines 10\u{2013}20"]
        );
        assert_eq!(cited_in_reference("- docs/a.md#l42"), ["docs/a.md#l42"]);
        assert_eq!(
            cited_in_reference("Source: src/blocks.ts#42"),
            ["src/blocks.ts#42"]
        );
        assert_eq!(
            cited_in_reference("- lib/handler.rs#123"),
            ["lib/handler.rs#123"]
        );
        assert_eq!(
            cited_in_reference("- src/calendar/blocks.ts 및 `user_sessions`와 `docks.get`"),
            ["src/calendar/blocks.ts", "user_sessions", "docks.get"]
        );
        assert_eq!(
            cited_in_reference("- `BlockLayout::draw()` 호출"),
            ["BlockLayout::draw()"]
        );
    }

    #[test]
    fn a_code_citation_is_a_path_a_path_with_a_line_or_a_code_identifier_in_a_span() {
        assert_eq!(
            cited("The check lives in src/booking/seat_hold.rs:88 and reads it."),
            ["src/booking/seat_hold.rs:88"]
        );
        assert_eq!(
            cited("It calls `SeatHold::release()` once."),
            ["SeatHold::release()"]
        );
        assert_eq!(
            cited("The `hold_ttl_seconds` setting and the `holdTimer` field."),
            ["hold_ttl_seconds", "holdTimer"]
        );
        assert_eq!(
            cited("Read docs/plan.md, crates/tide, ./run.sh and `Reminder.due_now`."),
            ["docs/plan.md", "./run.sh", "Reminder.due_now"]
        );
        assert_eq!(
            cited("canon.yaml에서 `seat_hold.rs`를 읽는다."),
            ["seat_hold.rs"]
        );
        assert_eq!(
            cited("src/lib.rs에서 읽는다 (web/src/a.ts:3-9)."),
            ["src/lib.rs", "web/src/a.ts:3-9"]
        );
        // UI text, flags, commands, prose with a slash, dates, routes and URLs are not citations.
        for miss in [
            "The `Save` button and the `Save draft` label.",
            "`iPhone` 이용자와 `iOS`·`macOS` 이용자, src/dst 두 지점.",
            "The `저장` button and the `No calendar shared` label.",
            "Pass `--project` to `canon briefs check`.",
            "Read and/or write, yes/no, read/write access.",
            "On 2026/10/21 the 1/2 share opens.",
            "The /settings/profile route and https://example.com/a/b.html open.",
            "Version v1.2 of the `OK` and `README` flows, e.g. this.",
            "입력/수정 화면에서 \"저장\"을 누른다.",
        ] {
            assert!(cited(miss).is_empty(), "{miss}: {:?}", cited(miss));
        }
    }
}
