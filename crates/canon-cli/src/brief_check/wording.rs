//! The closed phrase lists and the sentence-level detectors: phrases, asides, dates, decision history and sentence endings.

use crate::brief_check::prose::{plain, words, Scope, PAREN_LABEL_CHARS};
use crate::brief_check::structure::Out;
use crate::brief_check::{is_none_answer, Hit};
use crate::language::Shipped;

// ───────────────────────────── prose rules ─────────────────────────────

const KO_EVALUATIVE: [&str; 5] = ["중요하", "핵심이", "필요가 있", "바람직하", "의미가 있"];
const KO_CONNECTIVES: [&str; 5] = ["따라서", "결론적으로", "이처럼", "사실", "참고로"];
const KO_COLLOQUIAL: [&str; 11] = [
    "세요", "어요", "아요", "해요", "에요", "예요", "네요", "군요", "나요", "까요", "죠",
];
const KO_DEGREE: [&str; 4] = ["매우", "겨우", "무려", "고작"];
const EN_EVALUATIVE: [&str; 3] = ["it is important", "it is crucial", "it is essential"];
const EN_CONNECTIVES: [&str; 2] = ["therefore", "in conclusion"];
const EN_DEGREE: [&str; 3] = ["very", "really", "extremely"];

// ── Japanese lists (closed, like the Korean ones; no dictionary or analyser) ──
const JA_EVALUATIVE: [&str; 7] = [
    "重要であ",
    "重要です",
    "重要でし",
    "不可欠",
    "望ましい",
    "必要があ",
    "意義があ",
];
/// Opening connectives; `true` needs a boundary after it (`実際、`, `実際は`),
/// because `実際の画面` is not a connective.
const JA_CONNECTIVES: [(&str, bool); 6] = [
    ("したがって", false),
    ("結論として", false),
    ("このように", false),
    ("実際", true),
    ("ちなみに", false),
    ("要するに", false),
];
const JA_CONTRAST: [&str; 4] = ["のではなく", "ではなくて", "ではなく", "というより"];
/// Degree words, not read after a kanji (`確実に` is not `実に`).
const JA_DEGREE: [&str; 6] = ["非常に", "とても", "極めて", "かなり", "わずか", "実に"];
const JA_AI_VOCABULARY: [&str; 8] = [
    "シームレス",
    "堅牢",
    "包括的",
    "画期的",
    "革新的",
    "パラダイム",
    "シナジー",
    "最先端",
];
const JA_DECISION_NOTES: [&str; 11] = [
    "決定した",
    "決定しました",
    "決まった",
    "決まりました",
    "合意した",
    "合意しました",
    "確定した",
    "確定しました",
    "ことにした",
    "ことにしました",
    "議論の結果",
];
/// `prose.ja-wording`: weak phrases (a sentence ending in `かも` is one too)
/// and redundant phrases.
const JA_WEAK: [&str; 9] = [
    "かもしれない",
    "かもしれません",
    "と思う",
    "と思います",
    "可能性を示唆",
    "と思われる",
    "と考えられる",
    "だろう",
    "でしょう",
];
const JA_REDUNDANT: [&str; 8] = [
    "することができる",
    "することができます",
    "することが可能",
    "することが不可能",
    "であると言える",
    "であると言えます",
    "であると考えている",
    "であると考えています",
];
/// Endings that make a Japanese sentence polite (`です・ます` forms).
const JA_POLITE: [&str; 8] = [
    "でした",
    "です",
    "ました",
    "ます",
    "ません",
    "ましょう",
    "でしょう",
    "ください",
];

// ── 0.26 D3 lists and thresholds ──
//
// Calibration (0.26). Each threshold below was set against four corpora:
// canon's own briefs (the 11 `conformance/cases/**/brief.md`, which are
// legacy or template briefs, and the 6 eval-13 fixture briefs, all
// English), the public fixtures under `tests/fixtures/briefs/` (3 bad
// Korean, 2 good Korean, 2 good English, invented products), and, as an
// aggregate only, 14 Korean briefs of a private consumer repo (P1..P14,
// 2.1k-13.3k characters of text, all detected `ko`). The rule: a bad
// fixture and every private brief that shows a mechanism get a finding
// for it; the good fixtures and canon's own briefs get none.
//
// Briefs with at least one finding / findings, per corpus:
//
// | rule                   | private (14) | bad fixtures (3) | good fixtures (4) | canon's own (17) |
// |------------------------|--------------|------------------|-------------------|------------------|
// | prose.code-citation    | 14 / 472     | 3 / 50           | 0                 | 0                |
// | prose.parenthetical    | 14 / 38      | 3 / 11           | 0                 | 0                |
// | prose.decision-history | 14 / 29      | 3 / 23           | 0                 | 0                |
// | prose.ai-vocabulary    | 0 / 0        | 3 / 8            | 0                 | 0                |
// | prose.ko-ending        | 1 / 1        | 3 / 11           | 0                 | 0                |
// | prose.length           | 14 / 63      | 3 / 4            | 0                 | 0                |
//
// Notes. `prose.ai-vocabulary`: the private briefs hold none of the
// listed words, so the Korean list rests on the stock words themselves
// and on the bad fixtures, not on a measured hit. `prose.ko-ending`: the
// private briefs write plain `~다` almost everywhere (1420 sentences); the
// 1 finding is a polite `~ㅂ니다` sentence (an earlier count of 17 in 8
// briefs included plain `아니다`-type words), and every non-`~다` sentence
// ending in them is a list-item fragment, which is why a fragment is exempt.
// `prose.decision-history` flags every calendar date and a closed list of
// undated phrases, with no gating, and hits all 14 (the private dated notes
// read "<date> 운영자 결정 \"…\""); a date that is part of the behavior is
// kept and waived. The good fixtures, canon's own briefs and the eval-14
// final and after briefs draw none of the six rules. `prose.parenthetical`: private sections
// carry 4-10 asides per 1000 characters, a good fixture none, so the
// line sits at more than 4 per 1000 with at least 3 asides. `prose.length`:
// private Intent sections measure 600-1100 characters (budget 400), whole
// briefs 2100-13300 (budget 4000); every private brief is over at least
// one section budget, 11 of 14 over the total. Detection: the private
// briefs are 43-66% Hangul of their raw letters, code and all, and more
// once code is removed; the 30% line is covered by the language unit
// tests and the mixed-script scenarios.

/// Stock AI words and metaphors, lowercase. `(term, prefix)`: a `prefix`
/// term also matches the words it starts (`leverag` → leverages); any
/// term needs a word boundary before it.
const EN_AI_VOCABULARY: [(&str, bool); 19] = [
    ("seamless", true),
    ("robust", true),
    ("leverag", true),
    ("delve", true),
    ("delving", false),
    ("tapestry", false),
    ("north star", false),
    ("holistic", true),
    ("pivotal", false),
    ("cornerstone", false),
    ("bedrock", false),
    ("streamlin", true),
    ("empower", true),
    ("game-changer", true),
    ("cutting-edge", false),
    ("ever-evolving", false),
    ("in the realm of", false),
    ("plays a crucial role", false),
    ("testament to", false),
];
const KO_AI_VOCABULARY: [&str; 15] = [
    "원활",
    "매끄러",
    "매끄럽",
    "견고",
    "탄탄",
    "유기적",
    "시너지",
    "혁신적",
    "패러다임",
    "북극성",
    "나침반",
    "초석",
    "토대",
    "청사진",
    "한 단계 도약",
];

/// Undated decision-history phrases, matched as whole phrases
/// (`prose.decision-history` (b)), kept to past-tense decision acts a
/// behavior sentence does not use (round 5: 회의에서, `approved by`,
/// `decision on`, `decided to`, `as agreed`, `decided on`, `per the …
/// decision` all read as behavior and are not in it). The Korean list runs
/// on Korean-judged text, the English one on English-judged text; a date
/// (`find_date`) is (a) in every language.
const EN_DECISION_NOTES: [&str; 4] = ["we decided", "we agreed", "was decided", "it was agreed"];
const KO_DECISION_NOTES: [&str; 11] = [
    "결정했다",
    "결정했고",
    "결정하여",
    "결정됐다",
    "결정되었다",
    "정해졌다",
    "합의했다",
    "확정했다",
    "기로 했다",
    "논의 결과",
    "운영자 결정",
];
const EN_MONTHS: [&str; 23] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
    "Jan",
    "Feb",
    "Mar",
    "Apr",
    "Jun",
    "Jul",
    "Aug",
    "Sep",
    "Oct",
    "Nov",
    "Dec",
];

/// `(rule, matched phrase)` hits of the closed lists for one sentence.
pub(crate) fn phrase_hits(shipped: Shipped, sentence: &str) -> Vec<(&'static str, String)> {
    let s = plain(sentence);
    let mut hits = Vec::new();
    match shipped {
        Shipped::Ko => {
            if let Some(stem) = KO_EVALUATIVE.iter().find(|stem| s.contains(**stem)) {
                hits.push(("prose.evaluative", (*stem).to_string()));
            }
            let lead = s.trim_start_matches(['"', '\'', '(', '“', '‘']);
            if let Some(word) = KO_CONNECTIVES.iter().find(|w| {
                lead.strip_prefix(**w).is_some_and(|rest| {
                    rest.chars().next().is_none_or(|c| {
                        c.is_whitespace()
                            || c == ','
                            || (c == '은' && rest.chars().nth(1).is_none_or(char::is_whitespace))
                    })
                })
            }) {
                hits.push(("prose.connective", (*word).to_string()));
            }
            if let Some(at) = s.find("아니라") {
                if s[..at].trim_end().ends_with(['이', '가', '은', '는']) {
                    hits.push(("prose.contrast", "A가 아니라 B".to_string()));
                }
            }
            let end = s.trim_end_matches(['.', '!', '?', '~', '…', ')', '"', '\'', '”']);
            if let Some(ending) = KO_COLLOQUIAL.iter().find(|e| end.ends_with(**e)) {
                hits.push(("prose.colloquial", format!("~{ending}")));
            }
            if let Some(word) = s
                .split_whitespace()
                .find_map(|w| KO_DEGREE.iter().find(|d| w.starts_with(**d)))
            {
                hits.push(("prose.degree", (*word).to_string()));
            }
        }
        Shipped::En => {
            let lower = s.to_lowercase();
            if let Some(phrase) = EN_EVALUATIVE.iter().find(|p| lower.contains(**p)) {
                hits.push(("prose.evaluative", (*phrase).to_string()));
            }
            if let Some(word) = EN_CONNECTIVES.iter().find(|w| {
                lower
                    .strip_prefix(**w)
                    .is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphabetic()))
            }) {
                hits.push(("prose.connective", (*word).to_string()));
            }
            let mut ws = words(&lower);
            if ws.any(|w| w == "not") && ws.any(|w| w == "but") {
                hits.push(("prose.contrast", "not X but Y".to_string()));
            }
            let degree = words(&lower)
                .find(|w| EN_DEGREE.contains(w))
                .map(str::to_string);
            if let Some(word) = degree {
                hits.push(("prose.degree", word));
            }
        }
        Shipped::Ja => {
            if let Some(stem) = JA_EVALUATIVE.iter().find(|stem| s.contains(**stem)) {
                hits.push(("prose.evaluative", (*stem).to_string()));
            }
            let lead = s.trim_start_matches(['"', '\'', '(', '（', '「', '『', '“', '‘']);
            if let Some((word, _)) = JA_CONNECTIVES.iter().find(|(word, bounded)| {
                lead.strip_prefix(*word).is_some_and(|rest| {
                    !*bounded
                        || rest.is_empty()
                        || rest.starts_with(['、', '，', ',', 'は', ' '])
                        || rest.starts_with("には")
                })
            }) {
                hits.push(("prose.connective", (*word).to_string()));
            }
            if let Some(phrase) = JA_CONTRAST.iter().find(|p| s.contains(**p)) {
                hits.push(("prose.contrast", (*phrase).to_string()));
            }
            if let Some(word) = JA_DEGREE.iter().find(|d| after_non_han(&s, d)) {
                hits.push(("prose.degree", (*word).to_string()));
            }
            let end =
                s.trim_end_matches(['。', '！', '？', '.', '!', '?', '…', '」', '』', ')', '）']);
            if let Some(phrase) = JA_WEAK
                .iter()
                .find(|p| s.contains(**p))
                .map(|p| (*p).to_string())
                .or_else(|| end.ends_with("かも").then(|| "かも".to_string()))
            {
                hits.push(("prose.ja-wording", phrase));
            }
            if let Some(phrase) = JA_REDUNDANT.iter().find(|p| s.contains(**p)) {
                hits.push(("prose.ja-wording", (*phrase).to_string()));
            }
        }
    }
    if let Some(term) = match shipped {
        Shipped::En => en_ai_vocabulary(&s.to_lowercase()),
        Shipped::Ko => KO_AI_VOCABULARY
            .iter()
            .find(|w| s.contains(**w))
            .map(|w| (*w).to_string()),
        Shipped::Ja => JA_AI_VOCABULARY
            .iter()
            .find(|w| s.contains(**w))
            .map(|w| (*w).to_string()),
    } {
        hits.push(("prose.ai-vocabulary", term));
    }
    hits
}

/// Top-level `(…)` and `（…）` asides of `text` with their byte offsets,
/// outside code spans, labels ([`PAREN_LABEL_CHARS`]) excluded.
pub(crate) fn asides(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut in_code = false;
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in text.char_indices() {
        match c {
            '`' => in_code = !in_code,
            _ if in_code => {}
            '(' | '（' => {
                if depth == 0 {
                    start = at;
                }
                depth += 1;
            }
            ')' | '）' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let inner = text[start + c_len_at(text, start)..at].trim();
                    if inner.chars().count() > PAREN_LABEL_CHARS
                        || inner.contains(char::is_whitespace)
                    {
                        out.push((start, inner.to_string()));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Byte length of the character at `at`.
fn c_len_at(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(0, char::len_utf8)
}

/// The first date `s` writes: `2026-10-21` (also `/` and `.`),
/// `10월 21일`, `2026년 10월`, `12月15日`, `2026年12月15日`, `2026年12月`,
/// and for `english` also `Oct 21`, `October 21`, `21 October`.
fn find_date(s: &str, english: bool) -> Option<String> {
    let ch: Vec<char> = s.chars().collect();
    let run = |from: usize| {
        ch[from.min(ch.len())..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let text = |a: usize, b: usize| ch[a..b].iter().collect::<String>();
    // The end of a year-month, taking a following `15日` with it.
    let with_day = |mark: usize| {
        let d = run(mark + 1);
        if ch[mark] == '月' && (1..=2).contains(&d) && ch.get(mark + 1 + d) == Some(&'日') {
            mark + 2 + d
        } else {
            mark + 1
        }
    };
    for i in 0..ch.len() {
        if !ch[i].is_ascii_digit()
            || (i > 0
                && ((ch[i - 1].is_alphanumeric() && !is_japanese(ch[i - 1]))
                    || matches!(ch[i - 1], '.' | '-' | '/')))
        {
            continue;
        }
        let n = run(i);
        let after = i + n;
        if n == 4 {
            if let Some(&sep) = ch.get(after).filter(|c| matches!(c, '-' | '/' | '.')) {
                let m = run(after + 1);
                if (1..=2).contains(&m) && ch.get(after + 1 + m) == Some(&sep) {
                    let d = run(after + 2 + m);
                    if (1..=2).contains(&d) {
                        return Some(text(i, after + 2 + m + d));
                    }
                }
            }
            if matches!(ch.get(after), Some('년' | '年')) {
                let mut k = after + 1;
                while ch.get(k) == Some(&' ') {
                    k += 1;
                }
                let m = run(k);
                if (1..=2).contains(&m) && matches!(ch.get(k + m), Some('월' | '月')) {
                    return Some(text(i, with_day(k + m)));
                }
            }
        }
        if n <= 2 && matches!(ch.get(after), Some('월' | '月')) {
            let mut k = after + 1;
            while ch.get(k) == Some(&' ') {
                k += 1;
            }
            let d = run(k);
            if (1..=2).contains(&d) && matches!(ch.get(k + d), Some('일' | '日')) {
                return Some(text(i, k + d + 1));
            }
        }
    }
    if english {
        let tokens: Vec<&str> = s.split_whitespace().collect();
        let day = |t: &str| {
            let t = t.trim_matches(|c: char| !c.is_alphanumeric());
            let digits = t.chars().take_while(char::is_ascii_digit).count();
            (1..=2).contains(&digits)
                && (matches!(&t[digits..], "" | "st" | "nd" | "rd" | "th")
                    || !t[digits..].is_ascii())
        };
        let month = |t: &str| EN_MONTHS.contains(&t.trim_matches(|c: char| !c.is_alphanumeric()));
        for (i, t) in tokens.iter().enumerate() {
            let name = t.trim_matches(|c: char| !c.is_alphanumeric());
            if !month(name) || (name == "May" && i == 0) {
                continue;
            }
            if tokens.get(i + 1).is_some_and(|n| day(n)) {
                return Some(format!(
                    "{name} {}",
                    tokens[i + 1].trim_matches(|c: char| !c.is_alphanumeric())
                ));
            }
            let year = |t: &str| {
                let t = t.trim_matches(|c: char| !c.is_alphanumeric());
                t.len() == 4
                    && (t.starts_with("19") || t.starts_with("20"))
                    && t.bytes().all(|b| b.is_ascii_digit())
            };
            if tokens.get(i + 1).is_some_and(|n| year(n)) {
                return Some(format!(
                    "{name} {}",
                    tokens[i + 1].trim_matches(|c: char| !c.is_alphanumeric())
                ));
            }
            if i > 0 && day(tokens[i - 1]) {
                return Some(format!(
                    "{} {name}",
                    tokens[i - 1].trim_matches(|c: char| !c.is_alphanumeric())
                ));
            }
        }
    }
    None
}

/// The decision-history evidence of one sentence: a date, else a
/// decision-note phrase.
fn decision_history(shipped: Shipped, sentence: &str) -> Option<String> {
    let s = plain(sentence);
    // A date is language-independent: found in Korean-judged and English-judged text alike.
    if let Some(date) = find_date(&s, true) {
        return Some(date);
    }
    match shipped {
        Shipped::Ko => KO_DECISION_NOTES
            .iter()
            .find(|p| s.contains(**p))
            .map(|p| (*p).to_string()),
        Shipped::En => {
            let lower = s.to_lowercase();
            EN_DECISION_NOTES
                .iter()
                .find(|p| lower.contains(**p))
                .map(|p| (*p).to_string())
        }
        Shipped::Ja => JA_DECISION_NOTES
            .iter()
            .find(|p| s.contains(**p))
            .map(|p| (*p).to_string()),
    }
}

/// The first of [`EN_AI_VOCABULARY`] in lowercase `s`, with a word
/// boundary before it (and after it for a whole-word term).
fn en_ai_vocabulary(s: &str) -> Option<String> {
    EN_AI_VOCABULARY.iter().find_map(|(term, prefix)| {
        s.match_indices(term).find_map(|(at, _)| {
            let before = s[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            let after = *prefix
                || s[at + term.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_alphanumeric());
            (before && after).then(|| (*term).to_string())
        })
    })
}

/// How a Korean sentence ends when it is not the plain declarative `~다`
/// and not an ending `prose.colloquial` already owns, as the matched
/// ending. `None` for a plain `~다`, a question, a sentence that ends in
/// code, a quote or a non-Hangul character, a flow step (`→` clauses), a
/// "none" answer, and, for a list item, a fragment: only a polite,
/// imperative or hortative ending is reported there.
fn ko_ending(sentence: &str, item: bool) -> Option<String> {
    if sentence.contains('→') || is_none_answer(sentence) {
        return None;
    }
    let raw = sentence
        .trim()
        .trim_end_matches(['.', '!', '。', '*', '=', ' ']);
    if raw.ends_with(['`', '"', '\'', '”', '’', '」', '』', '>', '?', '？'])
        || sentence
            .trim_end()
            .trim_end_matches(['*', '='])
            .ends_with(['?', '？'])
    {
        return None;
    }
    let terminated = sentence
        .trim_end()
        .trim_end_matches(['*', '='])
        .ends_with(['.', '!', '。']);
    let s = plain(&strip_asides(raw));
    let end = s.trim_end_matches(|c: char| !c.is_alphanumeric());
    let last = end.chars().next_back()?;
    if !('\u{AC00}'..='\u{D7A3}').contains(&last) {
        return None;
    }
    let tilde = |suffix: &str| Some(format!("~{suffix}"));
    if is_polite_ending(end) {
        return tilde(&end[end.len() - 6..]);
    }
    if end.ends_with("십시오") {
        return tilde("십시오");
    }
    if KO_COLLOQUIAL.iter().any(|e| end.ends_with(e)) {
        return None;
    }
    if end.ends_with('요') {
        return tilde("요");
    }
    // Plain imperative: a terminated sentence (list item or not), not a
    // `label:` item, whose last word ends in 라 after a syllable with no final
    // consonant (하라, 해라, 보라, 두라, 오라, 남겨라, 줘라, 넣으라); a syllable
    // with a final consonant (달라, 갈라) never. Known false positives:
    // open-syllable nouns (보라 'purple', 카메라, 오페라), pinned in the
    // corpus; the remedy is a waiver with `match=`. A plain hortative ~자 is
    // not detected in list items, where it is the noun suffix of 참가자, 후보자,
    // 하자, 주자; outside list items the generic rule below reports it.
    if terminated && !end.contains(':') && end.ends_with('라') {
        if let Some(before) = end.chars().rev().nth(1) {
            if ('\u{AC00}'..='\u{D7A3}').contains(&before)
                && (before as u32 - 0xAC00).is_multiple_of(28)
            {
                return tilde("라");
            }
        }
    }
    if end.ends_with('다') || item || !terminated {
        return None;
    }
    end.split_whitespace().next_back().map(|w| format!("…{w}"))
}

/// Whether `end` ends in the polite `~ㅂ니다` / `~ㅂ니까` / `~ㅂ시다` form: the syllable
/// before `니다` has the final consonant ㅂ (합니다, 입니다, 없습니다). A word
/// whose plain form ends in `니다` (아니다, 지니다, 다니다) is not polite.
fn is_polite_ending(end: &str) -> bool {
    ["니다", "니까", "시다"].iter().any(|tail| {
        end.strip_suffix(tail)
            .and_then(|head| head.chars().next_back())
            .is_some_and(|c| {
                ('\u{AC00}'..='\u{D7A3}').contains(&c) && (c as u32 - 0xAC00) % 28 == 17
            })
    })
}

/// `s` without its parenthesized asides.
fn strip_asides(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '(' | '（' => depth += 1,
            ')' | '）' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Hiragana, katakana or a Han character.
fn is_japanese(c: char) -> bool {
    ('\u{3040}'..='\u{30FF}').contains(&c) || is_han(c)
}

fn is_han(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
}

/// Whether `term` is in `s` at a place not directly after a kanji.
fn after_non_han(s: &str, term: &str) -> bool {
    s.match_indices(term)
        .any(|(at, _)| !s[..at].chars().next_back().is_some_and(is_han))
}

/// The style of a Japanese sentence's predicate.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum JaStyle {
    Polite,
    Plain,
}

/// How a Japanese sentence ends, as its style and the matched ending: polite
/// when the predicate ends in a `です・ます` form, plain when it ends in a
/// verb's dictionary form, `た`, `だ` or an adjective's `い` (`ない`, `である`
/// included). `None` for a sentence with no style: a flow step (`→`), a
/// "none" answer, a question (`か`, `？`), an ending in a noun, code, a quote
/// or any non-hiragana character, and a fragment such as `設定の保存`.
pub(crate) fn ja_ending(sentence: &str) -> Option<(JaStyle, String)> {
    if sentence.contains('→') || is_none_answer(sentence) {
        return None;
    }
    let trimmed = sentence.trim().trim_end_matches(['*', '=', ' ']);
    if trimmed.ends_with(['?', '？']) {
        return None;
    }
    let raw = trimmed.trim_end_matches(['.', '!', '！', '。', ' ', '　']);
    if raw.ends_with(['`', '"', '\'', '”', '’', '」', '』', '>']) {
        return None;
    }
    let s = plain(&strip_asides(raw));
    let end = s.trim_end_matches(|c: char| !c.is_alphanumeric());
    if end.ends_with('か') {
        return None;
    }
    let last = end.chars().next_back()?;
    let hiragana = |c: char| ('\u{3041}'..='\u{3096}').contains(&c);
    if !hiragana(last) {
        return None;
    }
    if let Some(polite) = JA_POLITE.iter().find(|p| end.ends_with(**p)) {
        return Some((JaStyle::Polite, (*polite).to_string()));
    }
    if !matches!(
        last,
        'う' | 'く' | 'ぐ' | 'す' | 'つ' | 'ぬ' | 'ぶ' | 'む' | 'る' | 'た' | 'だ' | 'い'
    ) {
        return None;
    }
    let mut tail = end.chars().rev().take(2);
    let ending = match (tail.next(), tail.next()) {
        (Some(a), Some(b)) if hiragana(b) => format!("{b}{a}"),
        _ => last.to_string(),
    };
    Some((JaStyle::Plain, ending))
}

/// `prose.ja-ending` over one section's judged sentences, `(line, excerpt,
/// style, ending)`: a section in one style passes; in a mix the sentences of
/// the smaller style are reported, the polite ones on a tie.
pub(crate) fn ja_style_findings(
    out: &mut Out,
    key: Option<&str>,
    found: Vec<(usize, String, JaStyle, String)>,
) {
    let polite = found.iter().filter(|f| f.2 == JaStyle::Polite).count();
    let plain_count = found.len() - polite;
    if polite == 0 || plain_count == 0 {
        return;
    }
    let report = if polite <= plain_count {
        JaStyle::Polite
    } else {
        JaStyle::Plain
    };
    let (name, mine, theirs, other) = match report {
        JaStyle::Polite => ("polite です・ます", polite, plain_count, "plain だ・である"),
        JaStyle::Plain => ("plain だ・である", plain_count, polite, "polite です・ます"),
    };
    for (line, text, style, ending) in found {
        if style != report {
            continue;
        }
        out.push_hit(
            Hit {
                rule: "prose.ja-ending",
                hint: format!("ends in `{ending}`, the {name} style; this section has {mine} such and {theirs} {other} sentences; write the whole section in one style"),
                matched: ending,
            },
            key,
            line,
            text,
        );
    }
}

/// The 0.26 D3 hits of one sentence: `(rule, hint)`.
pub(crate) fn sentence_hits(
    shipped: Shipped,
    sentence: &str,
    item: bool,
    scope: Scope,
) -> Vec<Hit> {
    let mut hits = Vec::new();
    if scope.history {
        if let Some(note) = decision_history(shipped, sentence) {
            hits.push(Hit { rule: "prose.decision-history", hint: format!("matched `{note}`; a brief states behavior, not when it was decided; if the date is part of the behavior (an effective date), keep it and waive it with `match=\"{note}\"` and a reason"), matched: note });
        }
    }
    if shipped == Shipped::Ko {
        if let Some(ending) = ko_ending(sentence, item) {
            hits.push(Hit {
                rule: "prose.ko-ending",
                hint: format!("ends in `{ending}`; write the plain declarative ending ~다"),
                matched: ending,
            });
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asides_outside_code_count_unless_they_are_labels() {
        let found: Vec<String> =
            asides("a (one two) b (F1) c (30초) d `f(x)` (see later) e （전각 설명）.")
                .into_iter()
                .map(|(_, s)| s)
                .collect();
        assert_eq!(found, ["one two", "see later", "전각 설명"]);
        assert_eq!(asides("an (unclosed aside and a closed one) (x").len(), 1);
    }

    #[test]
    fn dates_are_found_in_each_pattern() {
        let date = |s: &str, en: bool| find_date(s, en);
        assert_eq!(
            date("On 2026-10-21 it changed.", true).as_deref(),
            Some("2026-10-21")
        );
        assert_eq!(
            date("회의(2026.10.2)에서", false).as_deref(),
            Some("2026.10.2")
        );
        assert_eq!(
            date("10월 21일 회의에서", false).as_deref(),
            Some("10월 21일")
        );
        assert_eq!(
            date("2026년 10월 개편", false).as_deref(),
            Some("2026년 10월")
        );
        assert_eq!(
            date("Changed Oct 21 by hand.", true).as_deref(),
            Some("Oct 21")
        );
        assert_eq!(
            date("Shipped 21 October.", true).as_deref(),
            Some("21 October")
        );
        assert_eq!(
            date("Planned for October 2026.", true).as_deref(),
            Some("October 2026")
        );
        assert_eq!(
            date("We meet on May 5th.", true).as_deref(),
            Some("May 5th")
        );
        for miss in [
            "Version 1.2.3 ships.",
            "May 5 attempts are allowed.",
            "Wait 10 seconds.",
            "3월에 한 번",
            "5개월 21일 동안",
            "2026 is a year.",
            "1/2 of the rows.",
        ] {
            assert_eq!(date(miss, true), None, "{miss}");
        }
        // A date wins over a phrase: one finding names the date.
        assert_eq!(
            decision_history(Shipped::Ko, "2026-09-14 회의에서 결정했다.").as_deref(),
            Some("2026-09-14")
        );
        assert_eq!(
            decision_history(Shipped::Ko, "회의에서 결정했다.").as_deref(),
            Some("결정했다")
        );
    }

    #[test]
    fn the_closed_ai_vocabulary_matches_words_not_substrings() {
        for hit in [
            "a seamless flow",
            "it leverages the cache",
            "a robust design",
            "let us delve into it",
            "the north star metric",
            "streamlining checkout",
        ] {
            assert!(en_ai_vocabulary(hit).is_some(), "{hit}");
        }
        for miss in [
            "a smooth flow",
            "the lever moves",
            "unrobust is not a word",
            "a pivotally placed cornerstones",
        ] {
            assert!(en_ai_vocabulary(miss).is_none(), "{miss}");
        }
        assert!(phrase_hits(Shipped::Ko, "원활한 경험이다.")
            .iter()
            .any(|(rule, _)| *rule == "prose.ai-vocabulary"));
        assert!(!phrase_hits(Shipped::Ko, "서버가 응답한다.")
            .iter()
            .any(|(rule, _)| *rule == "prose.ai-vocabulary"));
    }

    #[test]
    fn a_japanese_sentence_ending_is_polite_plain_or_not_judged() {
        let style = |s: &str| ja_ending(s).map(|(style, _)| style == JaStyle::Polite);
        for polite in [
            "設定を変更します。",
            "これは仕様です。",
            "保存しました。",
            "保存できません。",
            "確認しましょう。",
        ] {
            assert_eq!(style(polite), Some(true), "{polite}");
        }
        for plain_style in [
            "保存する。",
            "結果が表示される。",
            "保存した。",
            "保存しない。",
            "画面が速い。",
            "これは仕様だ。",
            "これは仕様である。",
        ] {
            assert_eq!(style(plain_style), Some(false), "{plain_style}");
        }
        for unjudged in [
            "設定の保存",
            "保存できますか。",
            "保存しますか？",
            "保存先は `a.txt`。",
            "「保存」。",
            "ユーザー。",
            "保存すること。",
            "なし。",
            "主催者は予定表を見て → 追加すると → 表示される。",
        ] {
            assert_eq!(style(unjudged), None, "{unjudged}");
        }
        assert_eq!(
            ja_ending("設定を変更します。").map(|(_, e)| e).as_deref(),
            Some("ます")
        );
        assert_eq!(
            ja_ending("結果を表示する。").map(|(_, e)| e).as_deref(),
            Some("する")
        );
    }

    #[test]
    fn the_japanese_lists_match_phrases_outside_code_spans() {
        let rules = |s: &str| -> Vec<(&'static str, String)> { phrase_hits(Shipped::Ja, s) };
        let has = |s: &str, rule: &str| rules(s).iter().any(|(r, _)| *r == rule);
        assert!(has("設定を保存することができる。", "prose.ja-wording"));
        assert!(has("遅くなるかもしれない。", "prose.ja-wording"));
        assert!(has("そうなる、かも。", "prose.ja-wording"));
        assert!(!has("`することができる` と書く。", "prose.ja-wording"));
        assert!(has("したがって一覧は並ぶ。", "prose.connective"));
        assert!(has("実際、一覧は並ぶ。", "prose.connective"));
        assert!(!has("実際の画面を開く。", "prose.connective"));
        assert!(has("名前の変更ではなく削除である。", "prose.contrast"));
        assert!(has("画面は非常に速い。", "prose.degree"));
        assert!(!has("確実に保存する。", "prose.degree"));
        assert!(has("堅牢な設計である。", "prose.ai-vocabulary"));
        assert!(has("保存する必要がある。", "prose.evaluative"));
        assert_eq!(
            decision_history(Shipped::Ja, "会議で決定した。").as_deref(),
            Some("決定した")
        );
    }

    #[test]
    fn japanese_dates_and_none_answers_are_read() {
        let date = |s: &str| find_date(s, false);
        assert_eq!(
            date("2026年12月15日に決定").as_deref(),
            Some("2026年12月15日")
        );
        assert_eq!(date("会議は12月15日です").as_deref(), Some("12月15日"));
        assert_eq!(date("2026年12月の会議").as_deref(), Some("2026年12月"));
        assert_eq!(date("の2026年12月15日").as_deref(), Some("2026年12月15日"));
        for miss in ["12月は寒い", "15日間", "3か月"] {
            assert_eq!(date(miss), None, "{miss}");
        }
        for none in ["なし。", "特になし。", "該当なし", "- なし"] {
            assert!(is_none_answer(none), "{none}");
        }
        assert!(!is_none_answer("なしにする。"));
    }

    #[test]
    fn a_korean_sentence_ending_is_plain_da_or_named() {
        let end = |s: &str, item: bool| ko_ending(s, item);
        assert_eq!(end("서버가 응답한다.", false), None);
        assert_eq!(end("서버가 응답합니다.", false).as_deref(), Some("~니다"));
        assert_eq!(end("다시 확인합시다.", false).as_deref(), Some("~시다"));
        assert_eq!(end("책을 다시 넣어라.", false).as_deref(), Some("~라"));
        assert_eq!(
            end("서류를 함께 살펴보자.", false).as_deref(),
            Some("…살펴보자"),
            "a plain hortative outside a list item is the generic rule's"
        );
        assert_eq!(
            end("고객에게 문자를 보내자.", true),
            None,
            "a plain hortative ~자 is not detected in a list item (참가자, 하자, 주자)"
        );
        for fragment in [
            "알림 받는 사람: 주최자, 참가자.",
            "상품 하자.",
            "선두 주자.",
            "주최자와 참가자.",
            "거절 사유: 하라.",
        ] {
            assert_eq!(end(fragment, true), None, "{fragment}");
        }
        for imperative in [
            "재고를 확인해라.",
            "요청은 로그로 남겨라.",
            "결과를 화면에 보여 줘라.",
            "사용자는 다시 시도하라.",
            "일찍 와라.",
        ] {
            assert_eq!(
                end(imperative, true).as_deref(),
                Some("~라"),
                "{imperative}"
            );
        }
        assert_eq!(end("사서를 부르십시오.", true).as_deref(), Some("~십시오"));
        assert_eq!(
            end("이 규칙은 로그인 화면.", false).as_deref(),
            Some("…화면")
        );
        assert_eq!(
            end("그렇게 해요.", false).as_deref(),
            None,
            "~요 in the colloquial list is prose.colloquial's"
        );
        assert_eq!(end("그렇게 하면 돼요.", false).as_deref(), Some("~요"));
        assert_eq!(end("그렇게 하면 된다는 말이에요.", false).as_deref(), None);
        assert_eq!(end("저장하세요.", false), None);
        assert_eq!(end("이 값은 좋지요.", false).as_deref(), Some("~요"));
        // Exempt: question, none answer, code or quote at the end, Latin end, flow step, aside-only tail.
        for exempt in [
            "무엇이 필요한가?",
            "없음.",
            "값은 `ok`.",
            "버튼은 \"저장\".",
            "이 값은 API.",
            "보고 → 누르면 → 열립니다.",
            "응답한다 (확인합니다).",
        ] {
            assert_eq!(end(exempt, false), None, "{exempt}");
        }
        // A list fragment is exempt, a polite list item is not; an unterminated tail is only judged when polite.
        assert_eq!(end("영수증 화면.", true), None);
        assert_eq!(end("영수증을 보냅니다.", true).as_deref(), Some("~니다"));
        assert_eq!(end("영수증 화면", false), None);
        assert_eq!(end("영수증이 열립니다", false).as_deref(), Some("~니다"));
        // Plain forms that end in 니다 are not polite.
        for plain in [
            "가정: 아니다.",
            "서버는 열쇠를 지니다.",
            "매일 학교에 다닌다.",
            "값이 다니다.",
        ] {
            assert_eq!(end(plain, false), None, "{plain}");
        }
        for polite in [
            "이것은 합니다.",
            "이것은 입니다.",
            "값이 없습니다.",
            "갑니다.",
        ] {
            assert_eq!(end(polite, false).as_deref(), Some("~니다"), "{polite}");
        }
    }
}
