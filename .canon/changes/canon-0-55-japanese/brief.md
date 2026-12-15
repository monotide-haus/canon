---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "language tags, rule ids and file names are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "language tags, rule ids and file names are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "language tags, rule ids and file names are the spelling of what this change adds"
  - rule: "prose.key-sentence"
    section: "outcome"
    reason: "the items are independent; no single one is the key"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the items are independent; no single one is the key"
---
# Briefs can be written in Japanese

Source: journey, 2026-12-15, GOAL 15.2 items 65 and 66 (「캐논도 한국어,영어만 되잖아. 이거 일본어도 되야해. 섹션 타이틀이 영어인건 유지. 헤더들. 헤더는 파싱지점 이고 걸킨의 키워드들도 영어인건 유지고.」), canon `78960408b` `crates/canon-cli/src/language.rs`, `brief_check.rs`, `brief_template.rs`.

## Intent

canon ships a brief template and prose rules for English and Korean only. A repo whose `language:` is `ja` gets the English template hints and no prose rules, so a Japanese brief is checked for structure but never for how it is written. The products canon serves are written in Korean, Japanese and English, so their teams need to write and check briefs in Japanese too. Section headings and Gherkin keywords stay English, because canon and every reader parse them.

## Desired outcome

- `language: ja` in `canon.yaml`, and `canon init --language ja`, select Japanese: the brief skeleton `canon changes create` writes has Japanese hints under the English headings.
- `canon briefs check` applies a Japanese prose rule list to a brief whose language resolves to `ja`, whether `language:` says so or the text's script does (kana already resolves to `ja`).
- The Japanese rules reuse the existing rule ids where the rule is the same (evaluative phrases, opening connectives, contrast, degree words, AI vocabulary, decision history, sentence length, paragraph length, key sentence, code citation), so `waive` entries and the docs keep their vocabulary.
- Two rules are Japanese only and get their own ids, as `prose.ko-ending` is Korean only. `prose.ja-ending` reports a brief that mixes the plain style (`だ`, `である`) with the polite style (`です`, `ます`) in its prose sentences, on each sentence of the minority style; either style alone passes. `prose.ja-wording` reports weak phrases (`かもしれない`, `と思われる`) and redundant phrases (`することができる`, `を行う`).
- Sentences end at `。` as well as `.`; sentence length for `ja` is counted in characters.
- Headings, `Approved:` and `Source:` lines, and Gherkin keywords stay English in every language.
- The guides that list shipped languages (`canon/skills`, the CLI help for `--language`, the `language.rs` module doc) name `ja`.

## User flow

1. F1 A team sets `language: ja` (or runs `canon init --language ja`) and creates a change → the skeleton carries Japanese hints under English headings.
2. F2 The team writes the brief in Japanese and runs `canon briefs check` → Japanese prose rules report findings with the same rule ids as `ko` and `en`.
3. F3 A brief written in Japanese in a repo with no `language:` → detection resolves it to `ja` and the same rules apply.

## Step detail

### F1 Template

Every hint key the `ko` template has gets a Japanese text. Headings come from the same English list.

### F2 Prose rules

The lists are closed and short, like the Korean ones. They come from the Japanese technical-writing preset `textlint-rule-preset-ja-technical-writing` (sentence length, no mixing of です・ます and だ・である, weak phrases, redundant phrases). The sentence-length limit is 100 characters, the preset's default. A list item that is a fragment (no predicate) is not judged for style.

### F3 Detection

`Tally::script` already maps kana to `ja`. With `ja` shipped, that resolution now selects rules instead of none. A brief whose sections differ in script keeps the per-section rule (`section_language`).

## Acceptance

- F1 Scenario: `canon init --language ja` writes `language: ja`, and `canon changes create` writes a skeleton whose headings are the English ones and whose hints are Japanese. Failure path: `language: 日本語` is refused as not a language tag, as today.
- F2 Scenario: a Japanese brief with `することができる` in Intent reports `prose.ja-wording`. Failure path: the same phrase in a code span is not reported.
- F2 Scenario: a brief that writes two prose sentences in `である` and one in `です` reports `prose.ja-ending` on the `です` sentence. Failure path: a brief written only in `です・ます` passes.
- F2 Scenario: a 101-character Japanese sentence in a normative section reports `prose.sentence-length`; a 100-character one does not.
- F3 Scenario: a brief written in Japanese in a repo with no `language:` prints `language: ja (detected)` and gets the Japanese rules. Failure path: a Korean section in that brief is judged by the Korean rules.

## Questions and assumptions

- Assumption: plain style (`だ・である`) and polite style (`です・ます`) are both allowed, and only mixing is reported. The preset's default prefers polite style in body text; canon does not pick a style for the team.
- Assumption: the Japanese lists are written from the preset and reviewed by a Japanese reader before shipping; canon carries no dictionary or morphological analyser, the same as for Korean.
- Question: does the documentation site (`packages/website`, which has a Korean copy) also need a Japanese copy? This brief assumes no; it is a separate change if wanted.

## Out of scope

- Translating CLI messages, the dashboard or the documentation site.
- Changing section headings or Gherkin keywords for any language.
- Prose rules for languages other than `en`, `ko` and `ja`.

## Materials

- Read: `crates/canon-cli/src/language.rs` (`Shipped`, `Tally::script`, `section_language`), `brief_check.rs` (`KO_*` lists, `phrase_hits`, `ko_ending`, `KO_SENTENCE_CHARS`), `brief_template.rs` (`guidance`), `tests/brief_prose.rs`, `tests/brief_check.rs`.
- Prior art: textlint-rule-preset-ja-technical-writing README (rules: sentence-length 100, no-mix-dearu-desumasu, ja-no-weak-phrase, ja-no-redundant-expression), https://github.com/textlint-ja/textlint-rule-preset-ja-technical-writing.
