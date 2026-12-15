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

canon ships section guidance and prose rules for English and Korean only. A repo whose `language:` is `ja` gets English guidance and no prose rules, so a Japanese brief is checked for structure but never for how it is written. The products canon serves are written in Korean, Japanese and English, so their teams need to write and check briefs in Japanese too. Section headings and Gherkin keywords stay English, because canon and every reader parse them.

## Desired outcome

- `language: ja` in `canon.yaml`, and `canon init --language ja`, select Japanese: the section guidance that `canon briefs check`, `canon briefs get` and the brief-shape skill show is Japanese. The skeleton `canon changes create` writes stays as today, English headings and the title only.
- `canon briefs check` applies a Japanese prose rule list to a brief whose language resolves to `ja`, whether `language:` says so or the text's script does (kana already resolves to `ja`).
- The Japanese rules reuse the existing rule ids where the rule is the same: evaluative phrases, opening connectives, contrast, degree words, AI vocabulary, decision history, parentheticals, sentence length, section and total length, paragraph length, key sentence and code citation. `waive` entries and the docs keep their vocabulary.
- Two rules are Japanese only and get their own ids, as `prose.ko-ending` is Korean only. `prose.ja-ending` reports a section that mixes the plain style with the polite style. `prose.ja-wording` reports weak and redundant phrases.
- A sentence ends at `。`, `！` or `？` whatever follows it, because Japanese prose writes the next sentence without a space. Sentence length for `ja` is counted in characters.
- A none answer reads `なし`, `特になし` and `該当なし` as it reads `없음` and `none`. A decision note recognises Japanese dates (`2026年12月15日`, `12月15日`).
- Headings, `Approved:` and `Source:` lines, and Gherkin keywords stay English in every language.
- The guides that list shipped languages (`canon/skills`, the CLI help for `--language`, the `language.rs` module doc) name `ja`.

## User flow

1. F1 A team sets `language: ja` (or runs `canon init --language ja`) and runs `canon briefs check` on an empty brief → each empty section is reported with Japanese guidance under its English heading.
2. F2 The team writes the brief in Japanese and runs `canon briefs check` → Japanese prose rules report findings with the same rule ids as `ko` and `en`.
3. F3 A brief written in Japanese in a repo with no `language:` → detection resolves it to `ja` and the same rules apply.

## Step detail

### F1 Template

Every guidance key `en` and `ko` have (ten today) gets a Japanese text. The `ja` guidance for questions and out of scope tells the writer to answer `なし。` when there is none, as the `ko` guidance does with `없음.`. Headings come from the same English list.

### F2 Prose rules

The lists are closed and short, like the Korean ones, and canon carries no dictionary or morphological analyser. They start from the Japanese technical-writing rules `textlint-rule-ja-no-weak-phrase` and `textlint-rule-ja-no-redundant-expression`. A phrase that needs a part-of-speech check to avoid false hits (`を行う` after a katakana or Latin noun, `処理を行う`) is left out.

Style (`prose.ja-ending`): a sentence is polite when its predicate ends in a `です` or `ます` form (`です`, `でした`, `ます`, `ました`, `ません`, `ましょう`). It is plain when it ends in any other predicate: a verb's plain form (`する`, `される`), the past `た`, the negative `ない`, an adjective's `い`, `だ` or `である`. A sentence that ends in a noun, code, a quote or a flow arrow has no style and is not judged, and a list item without a predicate is a fragment. Within one section, the sentences of the smaller style are reported; a tie reports the polite ones. A section in either style alone passes.

Length: the sentence limit is 100 characters, the preset's default. The section and total budgets for `ja` count characters with the same numbers as `ko`.

### F3 Detection

`Tally::script` already maps kana to `ja`. With `ja` shipped, that resolution now selects rules instead of none. A brief whose sections differ in script keeps the per-section rule (`section_language`).

## Acceptance

- F1 Scenario: with `language: ja`, `canon briefs check` on a new brief reports the empty `Desired outcome` with Japanese guidance under the English heading, and the skeleton file is the same as for `en`. Failure path: `language: 日本語` is refused as not a language tag, as today.
- F2 Scenario: a Japanese brief with `することができる` in Intent reports `prose.ja-wording`. Failure path: the same phrase in a code span is not reported.
- F2 Scenario: a section with `保存する。結果を表示する。設定を変更します。` reports `prose.ja-ending` on the third sentence. Failure path: a section written only in `です・ます` passes, and a list item `設定の保存` is not judged.
- F2 Scenario: a paragraph of two Japanese sentences joined without a space is read as two sentences; a 101-character sentence in a normative section reports `prose.sentence-length` and a 100-character one does not.
- F2 Scenario: `なし。` under Questions and assumptions counts as a none answer.
- F3 Scenario: a brief written in Japanese in a repo with no `language:` prints `language: ja (detected)` and gets the Japanese rules. Failure path: a Korean section in that brief is judged by the Korean rules.

## Questions and assumptions

- Assumption: plain style (`だ・である`) and polite style (`です・ます`) are both allowed, and only mixing is reported. The preset's default prefers polite style in body text; canon does not pick a style for the team.
- Assumption: the Japanese lists come from the two textlint rules above and from the reviewer's proposals (canon-reviewer-agy-ja, round 1), each checked once by a reader of Japanese before shipping.
- Question: does the documentation site (`packages/website`, which has a Korean copy) also need a Japanese copy? This brief assumes no; it is a separate change if wanted.

## Out of scope

- Translating CLI messages, the dashboard or the documentation site.
- Changing section headings or Gherkin keywords for any language.
- Prose rules for languages other than `en`, `ko` and `ja`.

## Materials

- Read: `crates/canon-cli/src/language.rs` (`Shipped`, `Tally::script`, `section_language`), `brief_check.rs` (`KO_*` lists, `phrase_hits`, `ko_ending`, `KO_SENTENCE_CHARS`), `brief_template.rs` (`guidance`), `tests/brief_prose.rs`, `tests/brief_check.rs`.
- Prior art: textlint-rule-preset-ja-technical-writing README (rules: sentence-length 100, no-mix-dearu-desumasu, ja-no-weak-phrase, ja-no-redundant-expression), https://github.com/textlint-ja/textlint-rule-preset-ja-technical-writing.

Approved: journey 2026-12-15T03:51:29Z — "clean plan review: round 2 approve, no open blocker (review 01M9VWVM09TVEP5T4KXED9AY9R)" (delegated to orchestrator secretariat-SEN under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01M9VWVM09TVEP5T4KXED9AY9R) (code tree 18e7be072f6db9996d316d51874a81a577dfdc6a) (brief sha256:04038fd744b6ace2403f59e6c1ae06c4866737459daeb7145883547182061beb)
