//! Scenarios `authoring.brief-check.01` … `.14` (0.26 D1–D3, #108): the
//! language a brief is judged in, the sections the prose rules read, and
//! the six rules that read one mechanism each, against the built `canon`
//! binary and the public fixture briefs in `tests/fixtures/briefs/`
//! (invented products; the Korean ones are written in the style the
//! mechanisms were measured on). `brief.codecite.01` … `.16` (0.62): a
//! draft that cites code is blocked, at the end of this file.

#[path = "support/hermetic.rs"]
mod hermetic;
mod support;
use std::path::Path;
use std::process::Output;

use serde_json::Value;
use tempfile::TempDir;

const NEW_RULES: [&str; 6] = [
    "prose.code-citation",
    "prose.parenthetical",
    "prose.decision-history",
    "prose.ai-vocabulary",
    "prose.ko-ending",
    "prose.length",
];

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/briefs")
            .join(name),
    )
    .unwrap_or_else(|e| panic!("fixture {name}: {e}"))
}

/// A `canon init` repo (`language:` set when `lang` is given) with
/// subject `demo` and change `add-login`.
fn repo_with_change(lang: Option<&str>) -> TempDir {
    let dir = TempDir::new().unwrap();
    let mut init = vec!["init", "--no-harness"];
    if let Some(lang) = lang {
        init.extend(["--language", lang]);
    }
    ok(dir.path(), &init);
    ok(
        dir.path(),
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        dir.path(),
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    );
    dir
}

fn write_brief(repo: &Path, text: &str) {
    std::fs::write(repo.join(".canon/changes/add-login/brief.md"), text).unwrap();
}

fn check(repo: &Path) -> (i32, Value) {
    let out = run(repo, &["briefs", "check", "add-login", "--json"]);
    let json: Value = serde_json::from_str(&stdout(&out))
        .unwrap_or_else(|e| panic!("not json ({e}): {}", stdout(&out)));
    // The report rides in `data`, also when blockers fail the envelope.
    (out.status.code().unwrap(), json["data"].clone())
}

/// The report of `text` judged in a repo with `lang` configured (or not).
fn judged(lang: Option<&str>, text: &str) -> Value {
    let dir = repo_with_change(lang);
    write_brief(dir.path(), text);
    check(dir.path()).1
}

fn findings(report: &Value) -> Vec<&Value> {
    report["findings"].as_array().unwrap().iter().collect()
}

fn rules(report: &Value) -> Vec<String> {
    findings(report)
        .iter()
        .map(|f| f["rule"].as_str().unwrap().to_string())
        .collect()
}

fn rules_in(report: &Value, section: &str) -> Vec<String> {
    findings(report)
        .iter()
        .filter(|f| f["section"] == section)
        .map(|f| f["rule"].as_str().unwrap().to_string())
        .collect()
}

fn hits<'a>(report: &'a Value, rule: &str) -> Vec<&'a Value> {
    findings(report)
        .into_iter()
        .filter(|f| f["rule"] == rule)
        .collect()
}

fn hits_owned(report: &Value, rule: &str) -> Vec<String> {
    hits(report, rule)
        .iter()
        .map(|f| f["section"].as_str().unwrap_or("brief").to_string())
        .collect()
}

fn new_rules(report: &Value) -> Vec<String> {
    rules(report)
        .into_iter()
        .filter(|r| NEW_RULES.contains(&r.as_str()))
        .collect()
}

/// `text` with `from` replaced by `to`, which must be there.
fn swap(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "`{from}` is not in the brief");
    text.replacen(from, to, 1)
}

/// authoring.brief-check.01: with no `language:`, a brief is judged in
/// the language its text is written in, and the output says which.
#[test]
fn authoring_brief_check_01_a_brief_is_judged_in_the_language_it_is_written_in() {
    let dir = repo_with_change(None);
    assert!(
        !std::fs::read_to_string(dir.path().join("canon.yaml"))
            .unwrap()
            .contains("\nlanguage:"),
        "no language: is set"
    );

    write_brief(dir.path(), &fixture("good-ko-lantern.md"));
    let (code, report) = check(dir.path());
    assert_eq!(
        (
            code,
            report["language"].as_str(),
            report["languageSource"].as_str()
        ),
        (0, Some("ko"), Some("detected")),
        "{report}"
    );
    assert!(report.get("languageNote").is_none(), "{report}");
    assert_eq!(rules(&report), Vec::<String>::new(), "{report}");
    let human = stdout(&run(dir.path(), &["briefs", "check", "add-login"]));
    assert_eq!(
        human
            .lines()
            .filter(|l| l.trim_start().starts_with("language:"))
            .count(),
        1,
        "{human}"
    );
    assert!(human.contains("language: ko (detected)"), "{human}");

    write_brief(dir.path(), &fixture("good-en-cobalt.md"));
    let (_, report) = check(dir.path());
    assert_eq!(
        (
            report["language"].as_str(),
            report["languageSource"].as_str()
        ),
        (Some("en"), Some("detected")),
        "{report}"
    );
    assert!(
        stdout(&run(dir.path(), &["briefs", "check", "add-login"]))
            .contains("language: en (detected)")
    );

    // The same Korean that the `en` rules would have waved through is judged by the `ko` rules.
    write_brief(dir.path(), &fixture("bad-ko-tidepool.md"));
    let (code, report) = check(dir.path());
    assert_eq!(
        (code, report["language"].as_str()),
        (1, Some("ko")),
        "the code it cites blocks the draft"
    );
    assert!(
        !hits(&report, "prose.ko-ending").is_empty()
            && !hits(&report, "prose.colloquial").is_empty(),
        "{report}"
    );

    // `canon brief show` reads the same resolution.
    assert!(stdout(&run(dir.path(), &["briefs", "get", "add-login"])).contains("polish"));
}

/// authoring.brief-check.02: a configured `language:` decides; when the
/// text reads as another language, one line says so.
#[test]
fn authoring_brief_check_02_a_configured_language_overrides_and_a_disagreeing_text_is_noted() {
    let dir = repo_with_change(Some("en"));
    write_brief(dir.path(), &fixture("bad-ko-tidepool.md"));
    let (code, report) = check(dir.path());
    assert_eq!(code, 1, "{report}");
    assert_eq!(
        (
            report["language"].as_str(),
            report["languageSource"].as_str()
        ),
        (Some("en"), Some("configured")),
        "{report}"
    );
    assert!(report["languageNote"].is_string(), "{report}");
    let human = stdout(&run(dir.path(), &["briefs", "check", "add-login"]));
    assert_eq!(
        human
            .lines()
            .filter(|l| l.trim_start().starts_with("language:"))
            .count(),
        1,
        "{human}"
    );
    // Judged in `en`: no Korean-only rule fires, the language-free ones still do.
    let found = rules(&report);
    assert!(
        !found.contains(&"prose.ko-ending".to_string())
            && !found.contains(&"prose.colloquial".to_string()),
        "{found:?}"
    );
    assert!(
        found.contains(&"prose.code-citation".to_string()),
        "{found:?}"
    );

    // Dates are language-independent; the Korean phrase list runs only on Korean-judged text.
    let dated = swap(
        &fixture("good-ko-lantern.md"),
        "- 태그를 읽지 못하면 책을 되돌려 주고 대출 목록은 바꾸지 않는다.",
        "- 2026-09-14 회의에서 결정했으며 대출 목록은 바꾸지 않는다.\n- 회의 뒤에 결정했다.",
    );
    let under_en = judged(Some("en"), &dated);
    let found = hits(&under_en, "prose.decision-history");
    assert_eq!(
        found.len(),
        1,
        "configured en: the date is one finding and the Korean phrase sentence draws none: {under_en}"
    );
    assert_eq!(found[0]["matched"], "2026-09-14");
    assert_eq!(
        hits(&judged(None, &dated), "prose.decision-history").len(),
        2,
        "detected ko: the date sentence and the phrase sentence"
    );

    // `ko` configured over an English brief reads as en the other way round; a matching text has no note.
    let ko = repo_with_change(Some("ko"));
    write_brief(ko.path(), &fixture("good-en-cobalt.md"));
    let (_, report) = check(ko.path());
    assert!(report["languageNote"].is_string(), "{report}");
    write_brief(ko.path(), &fixture("good-ko-lantern.md"));
    let (_, report) = check(ko.path());
    assert!(
        report.get("languageNote").is_none() && report["languageSource"] == "configured",
        "{report}"
    );
    assert!(
        stdout(&run(ko.path(), &["briefs", "check", "add-login"]))
            .contains("language: ko (configured)")
    );
}

/// authoring.brief-check.03: a section whose own script differs from the
/// brief's is judged in its own language.
#[test]
fn authoring_brief_check_03_a_section_in_another_script_is_judged_in_its_own_language() {
    // An English brief whose questions are written in Korean.
    let en = fixture("good-en-cobalt.md");
    let mixed = swap(
        &en,
        "- Assumed: invitees outside the organization share no calendar by default.",
        "- 조직 밖 초대 대상자의 캘린더 공유 기본값을 정해야 합니다.",
    );
    let report = judged(None, &mixed);
    assert_eq!(report["language"], "en", "{report}");
    assert_eq!(
        rules_in(&report, "questions"),
        ["prose.ko-ending"],
        "the Korean section gets the Korean rules: {report}"
    );
    assert!(
        rules_in(&report, "detail").is_empty() && rules_in(&report, "intent").is_empty(),
        "{report}"
    );

    // A Korean brief whose acceptance is English: judged by the English lists.
    let ko = fixture("good-ko-lantern.md");
    let mixed = swap(
        &ko,
        "- F1: 대출 중인 책을 넣으면 영수증이 열리고 대출 목록에서 그 책이 사라진다.\n- F2: 태그가 없는 책을 넣으면 오류 안내가 뜨고 대출 목록은 그대로다. ==**실패한 반납은 기록을 남기지 않는다.**==",
        "- F1: The receipt opens. Therefore it is very clear that the book leaves the loan list.\n- F2: A book without a tag shows the error and the loan list stays as it was. ==**A failed return leaves no record.**==",
    );
    let report = judged(None, &mixed);
    assert_eq!(report["language"], "ko", "{report}");
    let in_acceptance = rules_in(&report, "acceptance");
    assert!(
        in_acceptance.contains(&"prose.connective".to_string())
            && in_acceptance.contains(&"prose.degree".to_string()),
        "{in_acceptance:?}"
    );
    assert!(rules_in(&report, "outcome").is_empty(), "{report}");

    // A configured language is not overridden per section: the same Korean section that drew prose.ko-ending
    // above draws nothing when `en` is configured, and the Korean-only rule runs on it when `ko` is.
    let korean_questions = swap(
        &en,
        "- Assumed: invitees outside the organization share no calendar by default.",
        "- 조직 밖 초대 대상자의 캘린더 공유 기본값을 정해야 합니다.",
    );
    let configured_en = judged(Some("en"), &korean_questions);
    assert_eq!(configured_en["languageSource"], "configured");
    assert_eq!(
        rules_in(&configured_en, "questions"),
        Vec::<String>::new(),
        "{configured_en}"
    );
    let configured_ko = judged(Some("ko"), &korean_questions);
    assert_eq!(
        rules_in(&configured_ko, "questions"),
        ["prose.ko-ending"],
        "{configured_ko}"
    );
}

/// A complete brief (Japanese or Chinese headings and body) with a code
/// citation, a date and asides in it: the mechanisms the rules would read
/// in a language canon ships a list for.
fn cjk_brief(
    intent: &str,
    outcome: &str,
    step: &str,
    detail: &str,
    acceptance: &str,
    none: &str,
    headings: [&str; 7],
) -> String {
    let marked = |key: &str, role: &str, heading: &str, body: &str| {
        let _ = (role, heading);
        let english = match key {
            "intent" => "Intent",
            "outcome" => "Desired outcome",
            "flow" => "User flow",
            "detail" => "Step detail",
            "acceptance" => "Acceptance",
            "questions" => "Questions and assumptions",
            _ => "Out of scope",
        };
        format!("## {english}\n\n{body}\n\n")
    };
    format!(
        "# add-login\n\n{}{}{}{}{}{}{}",
        marked("intent", "context", headings[0], intent),
        marked("outcome", "normative", headings[1], outcome),
        marked("flow", "normative", headings[2], step),
        marked(
            "detail",
            "normative",
            headings[3],
            &format!("### F1 {}\n\n{detail}", headings[3])
        ),
        marked("acceptance", "normative", headings[4], acceptance),
        marked("questions", "question", headings[5], none),
        marked("out-of-scope", "context", headings[6], none),
    )
}

/// authoring.brief-check.04: Chinese text is named, gets the structure
/// rules and no prose rule but the code citation (Japanese has its own,
/// scenarios `.26`-`.33`).
#[test]
fn authoring_brief_check_04_chinese_script_is_named_and_gets_no_prose_rules_but_the_code_citation()
{
    let zh = cjk_brief(
        "团队成员在选择会议时间时看不到谁有空，因此很难找到合适的时间。按照 2026-10-01 会议上定下的方案，组织者选择时段时显示每位受邀者的忙碌时段。",
        "组织者打开时段选择器后可以看到所有受邀者的忙碌时段，并一次选定空闲时段。 ==**不显示事件标题。**==",
        "1. F1 组织者看到时段选择器 → 添加受邀者 → 看到对方的忙碌时段。 ==**忙碌时段在两秒内出现。**==",
        "忙碌时段的绘制由 `src/calendar/blocks.ts:42` 负责（按组织者的时区，重叠时合并，不显示标题）。 ==**不绘制事件标题。**==",
        "- F1: 添加受邀者后绘制忙碌时段。 ==**不绘制标题。**==",
        "无。",
        [
            "意图",
            "期望结果",
            "用户流程",
            "步骤详情",
            "验收条件",
            "问题与假设",
            "不在范围内",
        ],
    );
    let report = judged(None, &zh);
    assert_eq!(
        (
            report["language"].as_str(),
            report["languageSource"].as_str()
        ),
        (Some("zh"), Some("detected")),
        "{report}"
    );
    assert_eq!(
        rules(&report),
        ["prose.code-citation"],
        "no prose rule but the code citation reads zh text: {report}"
    );

    // The structure rules still apply to it.
    let dir = repo_with_change(None);
    write_brief(
        dir.path(),
        &swap(&zh, "## Out of scope\n", "Out of scope\n"),
    );
    let (code, report) = check(dir.path());
    assert_eq!(code, 1, "{report}");
    assert_eq!(report["language"], "zh");
    assert!(
        rules(&report).contains(&"brief.section-missing".to_string()),
        "{report}"
    );
    assert!(
        stdout(&run(dir.path(), &["briefs", "check", "add-login"]))
            .contains("language: zh (detected)")
    );
}

/// authoring.brief-check.05: Intent and Questions get the phrase rules
/// and the new rules; length, paragraph and key-sentence rules stay on
/// the normative sections; out of scope is judged for the code it cites alone.
#[test]
fn authoring_brief_check_05_intent_and_questions_are_judged_with_the_style_rules() {
    let en = fixture("good-en-cobalt.md");
    let long_sentence = "word ".repeat(40);
    let text = swap(
        &en,
        "Team members pick meeting times without seeing who is busy.",
        &format!(
            "Therefore it is important that members see who is busy, {long_sentence}see `PickerState` and src/picker/state.rs. We decided this on 2026-10-01."
        ),
    );
    let text = swap(
        &text,
        "- Assumed: invitees outside the organization share no calendar by default.",
        "- Is this very hard to build, see `slot_picker` in docs/notes.md?",
    );
    let text = swap(
        &text,
        "Recurring meetings.",
        &format!(
            "Therefore it is important to skip recurring meetings, see `rrule_parser` and src/rrule.rs, decided on 2026-10-02. {}",
            "Recurring meetings are not part of this change. ".repeat(20)
        ),
    );
    let report = judged(None, &text);
    let intent = rules_in(&report, "intent");
    for rule in [
        "prose.connective",
        "prose.evaluative",
        "prose.code-citation",
        "prose.decision-history",
    ] {
        assert!(
            intent.contains(&rule.to_string()),
            "{rule} missing from intent: {intent:?}"
        );
    }
    for never in [
        "prose.sentence-length",
        "prose.paragraph-length",
        "prose.key-sentence",
    ] {
        assert!(
            !intent.contains(&never.to_string()),
            "{never} must stay on normative sections: {intent:?}"
        );
    }
    let questions = rules_in(&report, "questions");
    assert!(
        questions.contains(&"prose.degree".to_string())
            && questions.contains(&"prose.code-citation".to_string()),
        "{questions:?}"
    );
    assert!(
        !questions.contains(&"prose.decision-history".to_string()),
        "a question may name when something was decided: {questions:?}"
    );
    assert_eq!(
        rules_in(&report, "out-of-scope"),
        ["prose.code-citation"],
        "out of scope is judged for the code it cites alone, not even for length: {report}"
    );
}

/// authoring.brief-check.06: `prose.code-citation` names the path,
/// `path:line` or identifier it matched; the one `Source:` line above the
/// first section and UI text are not citations.
#[test]
fn authoring_brief_check_06_a_code_citation_is_flagged_and_provenance_goes_on_one_source_line() {
    let en = fixture("good-en-cobalt.md");
    let cited = swap(
        &en,
        "- Blocks are drawn in the organizer's time zone.",
        "- Blocks are drawn in the organizer's time zone (see src/calendar/blocks.ts:42 and `BlockLayout::draw()`).",
    );
    let report = judged(None, &cited);
    let found = hits(&report, "prose.code-citation");
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["section"], "detail");
    let matched = found[0]["matched"].as_str().unwrap();
    assert!(
        matched.contains("src/calendar/blocks.ts:42") && matched.contains("BlockLayout::draw()"),
        "{matched}"
    );

    // `Source:` above the first section allows design/research docs without line numbers and governance IDs,
    // while still blocking code files, line numbers, functions and table/code identifiers.
    let sourced_doc = swap(
        &en,
        "## Intent",
        "Source: [Calendar design](docs/design/calendar.md#busy-preview), GT-100, dir_a1b2c3d4e5f6\n\n## Intent",
    );
    let sourced_doc = swap(
        &sourced_doc,
        "sees a \"No calendar shared\" label",
        "sees the `No calendar shared` label and the `Add invitee` button",
    );
    assert!(
        hits(&judged(None, &sourced_doc), "prose.code-citation").is_empty(),
        "line-number-free design doc refs and governance IDs on the Source line pass"
    );
    let sourced_code = swap(
        &en,
        "## Intent",
        "Source: src/calendar/blocks.ts:42\n\n## Intent",
    );
    assert_eq!(
        hits(&judged(None, &sourced_code), "prose.code-citation").len(),
        1,
        "code files and line numbers on the Source line block"
    );
    // Inside a section the same line is a citation, as any other line is.
    for line in [
        "Source: src/calendar/blocks.ts:42",
        "Provenance: src/calendar/blocks.ts:42",
    ] {
        let inside = swap(
            &en,
            "### F2 No shared calendar",
            &format!("{line}\n\n### F2 No shared calendar"),
        );
        assert_eq!(
            hits(&judged(None, &inside), "prose.code-citation").len(),
            1,
            "{line}"
        );
    }
    // A command, a slash between words and a name written with a capital are not citations.
    let commands = swap(
        &en,
        "- The invitee row shows the label and no blocks.",
        "- Run `canon brief check`, read/write access, src/dst pairs and an `iPhone` user on GitHub show the label and no blocks.",
    );
    assert!(hits(&judged(None, &commands), "prose.code-citation").is_empty());
    // A product written like a file reads as one.
    for product in ["App.js", "Next.js"] {
        let app = swap(
            &en,
            "- The invitee row shows the label and no blocks.",
            &format!("- The pick is saved by {product} as usual."),
        );
        assert_eq!(
            hits(&judged(None, &app), "prose.code-citation").len(),
            1,
            "{product}"
        );
    }
    let ko_slash = swap(
        &fixture("good-ko-lantern.md"),
        "- 반납함은 책 태그를 읽고 대출 목록에서 해당 책을 지운다.",
        "- 문자/메일 알림과 iOS 화면에서 반납함은 책 태그를 읽고 대출 목록에서 해당 책을 지운다.",
    );
    assert!(hits(&judged(None, &ko_slash), "prose.code-citation").is_empty());

    // Korean sentences cite the same way.
    let ko = swap(
        &fixture("good-ko-lantern.md"),
        "- 반납함은 책 태그를 읽고 대출 목록에서 해당 책을 지운다.",
        "- 반납함은 책 태그를 읽고 `loan_list`에서 해당 책을 지운다 (`src/kiosk/return.rs:31`).",
    );
    let found = hits(&judged(None, &ko), "prose.code-citation").len();
    assert_eq!(found, 1);
}

/// authoring.brief-check.07: `prose.parenthetical` reports the number of
/// asides, the characters measured and its threshold.
#[test]
fn authoring_brief_check_07_asides_above_the_density_are_flagged() {
    let ko = fixture("good-ko-lantern.md");
    let dense = swap(
        &ko,
        "- 반납함은 책 태그를 읽고 대출 목록에서 해당 책을 지운다.",
        "- 반납함은 책 태그를 읽고 (근거리 무선) 대출 목록에서 (서버 기준) 해당 책을 지운다 (지연 없이).",
    );
    let report = judged(None, &dense);
    let found = hits(&report, "prose.parenthetical");
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["section"], "detail");
    assert_eq!(found[0]["excerpt"], "(근거리 무선)");

    // Two asides, and labels such as (F1) or (30초), do not count.
    let few = swap(
        &ko,
        "- 반납함은 책 태그를 읽고 대출 목록에서 해당 책을 지운다.",
        "- 반납함은 책 태그를 읽고 (근거리 무선) 대출 목록에서 (서버 기준) 해당 책을 지운다 (F1) (30초) (ms).",
    );
    assert!(hits(&judged(None, &few), "prose.parenthetical").is_empty());
    let en = swap(
        &fixture("good-en-cobalt.md"),
        "- Blocks are drawn in the organizer's time zone.",
        "- Blocks are drawn (in the organizer's time zone) for every invitee (as busy), merged (when they overlap).",
    );
    assert_eq!(hits(&judged(None, &en), "prose.parenthetical").len(), 1);
}

/// authoring.brief-check.08: every calendar date, and a closed list of
/// undated decision phrases, in normative and Intent text is one
/// `prose.decision-history` finding; a question may name when something was
/// decided. The sentence corpus (`authoring_brief_check_08_corpus`) holds
/// the per-pattern cases.
#[test]
fn authoring_brief_check_08_dates_and_decision_notes_are_history_not_behavior() {
    let ko = fixture("good-ko-lantern.md");
    let text = swap(
        &ko,
        "무인 반납함은 책을 넣어도",
        "2026-09-14 회의에서 결정했으며 무인 반납함은 책을 넣어도",
    );
    let text = swap(
        &text,
        "- 태그를 읽지 못하면 책을 되돌려 주고 대출 목록은 바꾸지 않는다.",
        "- 태그를 읽지 못하면 책을 되돌려 주고 대출 목록은 바꾸지 않는다. 이 동작은 10월 21일부터 적용한다.",
    );
    let text = swap(
        &text,
        "- 영수증 용지가 떨어지면 화면 영수증만 보여 주는 것으로 가정한다.",
        "- 영수증 용지 문제는 2026-10-03 회의에서 결정했다.",
    );
    let report = judged(None, &text);
    let found = hits(&report, "prose.decision-history");
    let matched: Vec<(&str, String)> = found
        .iter()
        .map(|f| {
            (
                f["section"].as_str().unwrap(),
                f["matched"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        matched.len(),
        2,
        "intent and detail only, not the question: {report}"
    );
    assert_eq!(
        found[0]["matched"], "2026-09-14",
        "the matched value is its own field: {report}"
    );
    assert_eq!(matched[0].0, "intent");
    assert_eq!(
        (matched[1].0, matched[1].1.as_str()),
        ("detail", "10월 21일"),
        "a date that is part of the behavior is still a finding, to be waived: {matched:?}"
    );

    // A sentence with a date and a phrase is one finding; a table cell is read too.
    let both = swap(
        &ko,
        "무인 반납함은 책을 넣어도",
        "2026-09-14 회의에서 결정했으며 무인 반납함은 책을 넣어도",
    );
    assert_eq!(
        hits(&judged(None, &both), "prose.decision-history").len(),
        1
    );
    let cell = swap(
        &ko,
        "### F2 인식 실패\n",
        "| 항목 | 비고 |\n|---|---|\n| 반납 | 2026-09-14 |\n\n### F2 인식 실패\n",
    );
    assert_eq!(
        hits(&judged(None, &cell), "prose.decision-history").len(),
        1
    );

    // A waiver keeps an effective date.
    let waived = waive(
        &swap(
            &ko,
            "- 태그를 읽지 못하면 책을 되돌려 주고 대출 목록은 바꾸지 않는다.",
            "- 2026-12-01부터 연체 시 추가 요금이 붙는다.",
        ),
        "prose.decision-history",
        "detail",
        "effective date",
        None,
    );
    assert!(hits(&judged(None, &waived), "prose.decision-history").is_empty());
}

/// authoring.brief-check.09: `prose.ai-vocabulary` names the stock word
/// or metaphor from the closed list of the section's language.
#[test]
fn authoring_brief_check_09_stock_ai_vocabulary_is_named_in_each_language() {
    let en = fixture("good-en-cobalt.md");
    let text = swap(
        &en,
        "Show each invitee's busy blocks while the organizer chooses a slot.",
        "Leverage a seamless, robust picker as the north star.",
    );
    let report = judged(None, &text);
    let found = hits(&report, "prose.ai-vocabulary");
    assert_eq!(found.len(), 1, "one finding per sentence: {report}");
    assert_eq!(found[0]["section"], "intent");
    assert!(
        ["leverag", "seamless", "robust", "north star"]
            .iter()
            .any(|w| found[0]["matched"].as_str().unwrap().contains(w)),
        "{found:?}"
    );
    // The plain words next to them are not on the list.
    let plain = swap(
        &en,
        "Show each invitee's busy blocks while the organizer chooses a slot.",
        "Use a smooth picker that shows every invitee's busy blocks.",
    );
    assert!(hits(&judged(None, &plain), "prose.ai-vocabulary").is_empty());

    let ko = swap(
        &fixture("good-ko-lantern.md"),
        "반납 직후 화면과 문자로 영수증을 보여 준다.",
        "원활하고 견고한 반납 경험이 이번 변경의 북극성이다.",
    );
    let found = hits(&judged(None, &ko), "prose.ai-vocabulary").len();
    assert_eq!(found, 1);
    // The ㅂ-irregular adnominal form is caught too.
    let smooth = swap(
        &fixture("good-ko-lantern.md"),
        "반납 직후 화면과 문자로 영수증을 보여 준다.",
        "매끄러운 화면으로 영수증을 보여 준다.",
    );
    assert_eq!(hits(&judged(None, &smooth), "prose.ai-vocabulary").len(), 1);
}

/// authoring.brief-check.10: `prose.ko-ending` flags polite, `~십시오` and
/// plain imperative sentences everywhere and any other terminated non-list
/// sentence that is not `~다`; `prose.colloquial` keeps `~세요`; fragments,
/// labels and flow steps are exempt; a plain hortative `~자` in a list item is
/// not detected. The sentence corpus (`authoring_brief_check_10_corpus`)
/// holds the per-ending cases.
#[test]
fn authoring_brief_check_10_a_korean_sentence_not_ending_in_da_is_flagged() {
    let ko = fixture("good-ko-lantern.md");
    let text = swap(
        &ko,
        "- 문자 수신에 동의한 이용자에게는 같은 내용을 문자로도 보낸다.",
        "- 문자 수신에 동의한 이용자에게는 같은 내용을 문자로도 보냅니다.\n- 영수증을 확인하세요.\n- 다음 화면으로 넘어갑시다.\n- 책을 다시 넣어라.\n- 영수증 화면.",
    );
    let report = judged(None, &text);
    let endings: Vec<String> = hits(&report, "prose.ko-ending")
        .iter()
        .map(|f| f["matched"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(endings.len(), 3, "{report}");
    assert_eq!(endings, ["~니다", "~시다", "~라"]);
    // The polite `~세요` is prose.colloquial's, not reported twice.
    let colloquial = hits(&report, "prose.colloquial");
    assert_eq!(colloquial.len(), 1, "{report}");
    assert!(
        colloquial[0]["excerpt"]
            .as_str()
            .unwrap()
            .contains("확인하세요")
    );
    // A flow step is exempt; English text never gets the rule.
    let flow = swap(&ko, "→ 영수증 화면이 열린다.", "→ 영수증 화면이 열립니다.");
    assert!(
        hits(&judged(None, &flow), "prose.ko-ending").is_empty(),
        "flow-step clauses are exempt"
    );
    let en = swap(
        &fixture("good-en-cobalt.md"),
        "Recurring meetings.",
        "Recurring meetings are planned.",
    );
    assert!(hits(&judged(None, &en), "prose.ko-ending").is_empty());
}

/// authoring.brief-check.11: `prose.length` states the measured
/// characters and the budget, per section and for the whole brief.
#[test]
fn authoring_brief_check_11_a_section_or_brief_over_its_character_budget_is_flagged() {
    let ko = fixture("good-ko-lantern.md");
    let long = "이용자는 반납함 앞에서 책을 넣고 화면에 뜨는 안내를 읽은 뒤 영수증을 받아 간다. "
        .repeat(8);
    let text = swap(
        &ko,
        "무인 반납함은 책을 넣어도",
        &format!("{long}무인 반납함은 책을 넣어도"),
    );
    let report = judged(None, &text);
    let found = hits(&report, "prose.length");
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["section"], "intent");

    // The whole brief against its own budget: the finding has no section.
    let filler: String = (0..80).map(|i| format!("- 항목 {i}: 반납함은 책 태그를 읽고 대출 목록에서 해당 책을 지운 뒤 영수증을 보여 준다.\n")).collect();
    let text = swap(
        &ko,
        "### F2 인식 실패\n",
        &format!("{filler}\n### F2 인식 실패\n"),
    );
    let report = judged(None, &text);
    let total: Vec<&Value> = findings(&report)
        .into_iter()
        .filter(|f| f["rule"] == "prose.length" && f["section"].is_null())
        .collect();
    assert_eq!(total.len(), 1, "{report}");
    // English budgets are larger: the same brief length is fine in en.
    // An English brief whose detail is over the Korean budget (2500) and under the English one (3500).
    let en = fixture("good-en-cobalt.md");
    let filler: String = (0..40)
        .map(|i| {
            format!(
                "- Rule {i}: the invitee row draws one merged block for overlapping busy time.\n"
            )
        })
        .collect();
    let en_long = swap(
        &en,
        "### F2 No shared calendar",
        &format!("{filler}\n### F2 No shared calendar"),
    );
    assert!(
        hits(&judged(None, &en_long), "prose.length").is_empty(),
        "within the English budget"
    );
    let as_ko = hits_owned(&judged(Some("ko"), &en_long), "prose.length");
    assert!(
        as_ko.contains(&"detail".to_string()),
        "the same brief is over the Korean budget when ko is configured: {as_ko:?}"
    );
    // Out of scope has no budget of its own: a long one is not flagged for itself.
    let long_scope = swap(
        &ko,
        "연체료 정산은 다루지 않는다.",
        &"연체료 정산은 다루지 않는다. ".repeat(30),
    );
    assert!(rules_in(&judged(None, &long_scope), "out-of-scope").is_empty());
}

/// authoring.brief-check.12: each new advisory rule is waived with the existing
/// waiver comment; the whole-brief length finding with section key `brief`.
#[test]
fn authoring_brief_check_12_a_waiver_clears_each_new_advisory_rule_in_its_section() {
    let report = judged(None, &fixture("bad-ko-tidepool.md"));
    let mut text = fixture("bad-ko-tidepool.md");
    let mut waived = Vec::new();
    for f in findings(&report) {
        let rule = f["rule"].as_str().unwrap();
        if !NEW_RULES.contains(&rule) || rule == "prose.code-citation" {
            continue;
        }
        let section = f["section"].as_str().unwrap_or("brief");
        if !waived.contains(&(rule.to_string(), section.to_string())) {
            text = waive(&text, rule, section, "fixture waiver", None);
            waived.push((rule.to_string(), section.to_string()));
        }
    }
    for rule in NEW_RULES
        .into_iter()
        .filter(|rule| *rule != "prose.code-citation")
    {
        assert!(
            waived.iter().any(|(r, _)| r == rule),
            "the bad fixture shows {rule}: {waived:?}"
        );
    }
    let report = judged(None, &text);
    assert!(
        new_rules(&report)
            .iter()
            .all(|rule| rule == "prose.code-citation"),
        "{report}"
    );
    assert!(
        report["waivers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|w| w["applied"] == true && w["level"] == "warn"),
        "{report}"
    );

    // A waiver for another section clears nothing.
    let elsewhere = waive(
        &fixture("bad-ko-tidepool.md"),
        "prose.ko-ending",
        "intent",
        "x",
        None,
    );
    assert!(!hits(&judged(None, &elsewhere), "prose.ko-ending").is_empty());

    // `match="<text>"` clears only the findings that contain it: an effective date is waived, the dated decision note stays.
    let ko = fixture("good-ko-lantern.md");
    let detail = swap(
        &ko,
        "- 태그를 읽지 못하면 책을 되돌려 주고 대출 목록은 바꾸지 않는다.",
        "- 연체 요금은 2026-12-01부터 붙는다.\n- 이 방식은 2026-09-14 회의에서 결정했다.",
    );
    assert_eq!(
        hits(&judged(None, &detail), "prose.decision-history").len(),
        2
    );
    let only = waive(
        &detail,
        "prose.decision-history",
        "detail",
        "effective date",
        Some("2026-12-01"),
    );
    let report = judged(None, &only);
    let left = hits(&report, "prose.decision-history");
    assert_eq!(left.len(), 1, "{report}");
    assert_eq!(
        left[0]["matched"], "2026-09-14",
        "the dated decision note stays: {report}"
    );
    assert_eq!(
        (
            report["waivers"][0]["match"].as_str(),
            report["waivers"][0]["applied"].as_bool()
        ),
        (Some("2026-12-01"), Some(true)),
        "{report}"
    );
    // The matched value is its own field: a date past the 80-character excerpt is still matched.
    let long = swap(
        &ko,
        "- 태그를 읽지 못하면 책을 되돌려 주고 대출 목록은 바꾸지 않는다.",
        "- 이용자가 반납함 앞에서 책을 넣고 화면에 뜨는 안내를 읽은 뒤 영수증을 받아 가는 동안 연체 요금은 계속 계산되며 대출 목록에서 책이 빠지기 전까지 하루 단위로 쌓이고 이 요금은 2026-12-01부터 붙는다.",
    );
    let unwaived = judged(None, &long);
    let cut = hits(&unwaived, "prose.decision-history")[0]["excerpt"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        !cut.contains("2026-12-01"),
        "the date is past the cut excerpt: {cut}"
    );
    let report = judged(
        None,
        &waive(
            &long,
            "prose.decision-history",
            "detail",
            "effective date",
            Some("2026-12-01"),
        ),
    );
    assert!(
        hits(&report, "prose.decision-history").is_empty(),
        "{report}"
    );
    // Without match the waiver clears the rule in the whole section, as before.
    let whole = waive(&detail, "prose.decision-history", "detail", "all", None);
    assert!(hits(&judged(None, &whole), "prose.decision-history").is_empty());
    // A reason that only mentions `match=` inside its quotes is a plain, section-wide waiver.
    let inside_reason = waive(
        &detail,
        "prose.decision-history",
        "detail",
        "x match=y",
        None,
    );
    let report = judged(None, &inside_reason);
    assert!(
        rules(&report).iter().all(|r| r != "brief.waiver-invalid")
            && hits(&report, "prose.decision-history").is_empty(),
        "{report}"
    );
    // `match=` compares the matched text and the excerpt, never the hint: words from the hint clear nothing.
    for hint_word in ["effective date", "date", "waive", "reason"] {
        let text = waive(
            &detail,
            "prose.decision-history",
            "detail",
            "x",
            Some(hint_word),
        );
        assert_eq!(
            hits(&judged(None, &text), "prose.decision-history").len(),
            2,
            "match={hint_word:?} must clear nothing"
        );
    }
    // A match that fits nothing waives nothing; a malformed match is a blocker.
    let nothing = waive(
        &detail,
        "prose.decision-history",
        "detail",
        "x",
        Some("2030-01-01"),
    );
    let report = judged(None, &nothing);
    assert_eq!(
        (
            hits(&report, "prose.decision-history").len(),
            report["waivers"][0]["applied"].as_bool()
        ),
        (2, Some(false))
    );
    for malformed in [
        "rule: prose.nope\n    section: detail\n    reason: x\n",
        "rule: prose.decision-history\n    section: detail\n    reason: \"\"\n",
        "rule: prose.decision-history\n    section: detail\n    reason: x\n    match: \"\"\n",
        "rule: prose.decision-history\n    section: detail\n    reason: x\n    when: now\n",
        "rule: prose.decision-history\n    reason: x\n",
    ] {
        let text = format!("---\nwaive:\n  - {malformed}---\n\n{detail}");
        let report = judged(None, &text);
        assert_eq!(
            rules(&report)
                .iter()
                .filter(|r| *r == "brief.waiver-invalid")
                .count(),
            1,
            "{malformed}: {report}"
        );
        assert_eq!(
            hits(&report, "prose.decision-history").len(),
            2,
            "an invalid waiver clears nothing: {report}"
        );
    }
}

/// authoring.brief-check.13: the good fixtures stay free of every new
/// rule (and every other), the bad fixtures show each mechanism.
#[test]
fn authoring_brief_check_13_good_briefs_are_clean_and_bad_briefs_show_every_mechanism() {
    for name in [
        "good-ko-lantern.md",
        "good-ko-puddle.md",
        "good-en-cobalt.md",
        "good-en-meadow.md",
    ] {
        let report = judged(None, &fixture(name));
        assert_eq!(rules(&report), Vec::<String>::new(), "{name}: {report}");
    }
    for name in [
        "bad-ko-tidepool.md",
        "bad-ko-ledgerleaf.md",
        "bad-ko-marigold.md",
    ] {
        let report = judged(None, &fixture(name));
        assert_eq!(report["language"], "ko", "{name}");
        let found = rules(&report);
        for rule in [
            "prose.code-citation",
            "prose.parenthetical",
            "prose.decision-history",
            "prose.ai-vocabulary",
        ] {
            assert!(
                found.contains(&rule.to_string()),
                "{name} lacks {rule}: {found:?}"
            );
        }
        assert!(found.contains(&"prose.ko-ending".to_string()), "{name}");
        assert!(
            rules_in(&report, "intent").contains(&"prose.parenthetical".to_string())
                || rules_in(&report, "intent").contains(&"prose.length".to_string()),
            "{name}: {found:?}"
        );
    }
    // `prose.length` is shown by the longest bad brief and every one of them is over some budget.
    let long = judged(None, &fixture("bad-ko-tidepool.md"));
    assert!(!hits(&long, "prose.length").is_empty(), "{long}");
    for name in ["bad-ko-ledgerleaf.md", "bad-ko-marigold.md"] {
        assert!(
            !hits(&judged(None, &fixture(name)), "prose.length").is_empty(),
            "{name}"
        );
    }
}

/// authoring.brief-check.14: `canon status` and the ship guard judge the
/// brief in the same detected language.
#[test]
fn authoring_brief_check_14_status_counts_the_findings_of_the_detected_language() {
    let dir = repo_with_change(None);
    write_brief(dir.path(), &fixture("bad-ko-tidepool.md"));
    let status: Value =
        serde_json::from_str(&stdout(&ok(dir.path(), &["status", "--json"]))).unwrap();
    let (_, report) = check(dir.path());
    let advisories = report["counts"]["advisories"].as_u64().unwrap();
    assert!(advisories > 0, "{report}");
    assert_eq!(
        status["data"]["subjects"][0]["briefs"][0]["findings"]["advisories"].as_u64(),
        Some(advisories),
        "status and brief check agree: {status}"
    );

    write_brief(dir.path(), &fixture("good-ko-lantern.md"));
    let status: Value =
        serde_json::from_str(&stdout(&ok(dir.path(), &["status", "--json"]))).unwrap();
    assert_eq!(
        status["data"]["subjects"][0]["briefs"][0]["findings"]["advisories"]
            .as_u64()
            .unwrap_or(0),
        0,
        "{status}"
    );
}

/// authoring.brief-check.15: a markdown table is not read as sentences.
#[test]
fn authoring_brief_check_15_a_markdown_table_is_not_measured_as_a_sentence() {
    let ko = fixture("good-ko-lantern.md");
    let rows: String = (1..=6).map(|i| format!("| 상태 {i} | 반납함은 책 태그를 읽고 대출 목록에서 해당 책을 지운 뒤 영수증을 화면과 문자로 보여 준다 | 이용자에게 보인다 |\n")).collect();
    let table = format!("| 상태 | 동작 | 결과 |\n|---|---|---|\n{rows}\n");
    let text = swap(
        &ko,
        "### F2 인식 실패\n",
        &format!("{table}### F2 인식 실패\n"),
    );
    let report = judged(None, &text);
    assert_eq!(
        rules(&report),
        Vec::<String>::new(),
        "no sentence, paragraph, aside or ending rule reads a table: {report}"
    );

    // The token rules read the cells: a path with a line, an identifier, a dated decision note, stock vocabulary.
    let cells =
        "| 2026-09-14 회의에서 결정했다 | `src/kiosk/return.rs:31`, `loan_list` | 원활한 경험 |\n";
    let text = swap(
        &ko,
        "### F2 인식 실패\n",
        &format!("| 항목 | 값 | 비고 |\n|---|---|---|\n{cells}\n### F2 인식 실패\n"),
    );
    let report = judged(None, &text);
    let found = rules_in(&report, "detail");
    for rule in [
        "prose.decision-history",
        "prose.code-citation",
        "prose.ai-vocabulary",
    ] {
        assert!(
            found.contains(&rule.to_string()),
            "{rule} missing from {found:?}"
        );
    }
    assert!(
        !found.contains(&"prose.sentence-length".to_string())
            && !found.contains(&"prose.parenthetical".to_string()),
        "{found:?}"
    );

    // `prose.length` still counts the table's characters.
    let big: String = (0..40).map(|i| format!("| 상태 {i} | 반납함은 책 태그를 읽고 대출 목록에서 해당 책을 지운 뒤 영수증을 화면과 문자로 보여 준다 | 이용자에게 보인다 |\n")).collect();
    let text = swap(
        &ko,
        "### F2 인식 실패\n",
        &format!("| 상태 | 동작 | 결과 |\n|---|---|---|\n{big}\n### F2 인식 실패\n"),
    );
    let report = judged(None, &text);
    assert_eq!(
        hits_owned(&report, "prose.length")
            .first()
            .map(String::as_str),
        Some("detail"),
        "{report}"
    );
}

/// Runs each row of a sentence corpus (`expect<TAB>kind<TAB>sentence`) in
/// the detail section of a good fixture (Korean rows in the Korean one) and
/// checks that `rule` fires on exactly the `hit` rows, in-process.
fn corpus_misses(file: &str, rule: &str) -> Vec<String> {
    use canon_cli::{
        brief_check::{evaluate, prose_tally},
        language::resolve,
    };
    let table = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(file),
    )
    .unwrap();
    let (ko, en) = (fixture("good-ko-lantern.md"), fixture("good-en-cobalt.md"));
    let mut wrong = Vec::new();
    let mut rows = 0;
    for line in table
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
    {
        let mut cols = line.splitn(3, '\t');
        let (expect, kind, sentence) = (
            cols.next().unwrap(),
            cols.next().unwrap(),
            cols.next().unwrap(),
        );
        let (base, anchor) = if sentence.is_ascii() {
            (&en, "### F2 No shared calendar\n")
        } else {
            (&ko, "### F2 인식 실패\n")
        };
        let inserted = if kind == "item" {
            format!("- {sentence}\n\n")
        } else {
            format!("{sentence}\n\n")
        };
        let text = swap(base, anchor, &format!("{inserted}{anchor}"));
        let found = evaluate(&text, &resolve(None, &prose_tally(&text)), None, None)
            .findings
            .iter()
            .filter(|f| f.rule == rule && f.section.as_deref() == Some("detail"))
            .count();
        rows += 1;
        if (expect == "hit") != (found == 1) || found > 1 {
            wrong.push(format!("{expect} {kind}: {sentence} (found {found})"));
        }
    }
    assert!(rows != 0, "the corpus is read");
    wrong
}

/// authoring.brief-check.08: the decision-history corpus, every sentence
/// the reviewers used plus private-style notes, with its expected hit.
#[test]
fn authoring_brief_check_08_corpus() {
    let wrong = corpus_misses("prose-decision-history.tsv", "prose.decision-history");
    assert!(
        wrong.is_empty(),
        "{} row(s) wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// authoring.brief-check.10: the ko-ending corpus, in both directions.
#[test]
fn authoring_brief_check_10_corpus() {
    let wrong = corpus_misses("prose-ko-ending.tsv", "prose.ko-ending");
    assert!(
        wrong.is_empty(),
        "{} row(s) wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// `text` with one more entry in its frontmatter `waive` list (a new frontmatter when it has none).
fn waive(text: &str, rule: &str, section: &str, reason: &str, matching: Option<&str>) -> String {
    let q = |v: &str| serde_json::to_string(v).unwrap();
    let mut entry = format!(
        "  - rule: {}\n    section: {}\n    reason: {}\n",
        q(rule),
        q(section),
        q(reason)
    );
    if let Some(m) = matching {
        entry.push_str(&format!("    match: {}\n", q(m)));
    }
    match text.strip_prefix("---\nwaive:\n") {
        Some(rest) => format!("---\nwaive:\n{entry}{rest}"),
        None => format!("---\nwaive:\n{entry}---\n\n{text}"),
    }
}

const JA_HEADINGS: [&str; 7] = [
    "意図",
    "期待する結果",
    "ユーザーの流れ",
    "ステップの詳細",
    "受け入れ条件",
    "質問と前提",
    "対象外",
];
const JA_INTENT: &str = "会議の時間を決めるとき、参加者の予定が見えず、空いている時間を探すのに時間がかかる。主催者が時間を選ぶあいだ、参加者の予定を表示する。";
const JA_DETAIL: &str = "予定の描画では、重なる予定を結合する。 ==**予定の題名は描画しない。**==";

/// A complete Japanese brief in the plain style; no rule reads it, unless
/// the test swaps in the sentence the rule is about.
fn ja_brief(intent: &str, detail: &str, none: &str) -> String {
    cjk_brief(
        intent,
        "主催者は予定表を開くと、全員の予定が見える。 ==**予定の詳細は表示されない。**==",
        "1. F1 主催者は予定表を見て → 参加者を追加すると → その人の予定が表示される。 ==**表示は二秒以内に行われる。**==",
        detail,
        "- F1: 参加者を追加すると予定が描画される。 ==**題名は描画されない。**==",
        none,
        JA_HEADINGS,
    )
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

/// authoring.brief-check.26: with `language: ja` the guidance of an empty
/// section is Japanese under the English heading, and the skeleton is the
/// one `en` gets.
#[test]
fn authoring_brief_check_26_a_new_brief_in_a_ja_repo_is_guided_in_japanese_under_english_headings()
{
    let ja = repo_with_change(Some("ja"));
    let en = repo_with_change(None);
    let skeleton = |dir: &TempDir| {
        std::fs::read_to_string(dir.path().join(".canon/changes/add-login/brief.md")).unwrap()
    };
    assert_eq!(
        skeleton(&ja),
        skeleton(&en),
        "the skeleton does not depend on the language"
    );
    assert!(skeleton(&ja).contains("## Desired outcome\n"));

    let (_, report) = check(ja.path());
    assert_eq!(
        (
            report["language"].as_str(),
            report["languageSource"].as_str()
        ),
        (Some("ja"), Some("configured")),
        "{report}"
    );
    let outcome = hits(&report, "brief.placeholder")
        .into_iter()
        .find(|f| f["section"] == "outcome")
        .unwrap_or_else(|| panic!("the empty Desired outcome is reported: {report}"));
    let hint = outcome["hint"].as_str().unwrap();
    assert!(
        hint.contains("出荷後に、ユーザーの側から観察できる状態"),
        "{hint}"
    );
    assert!(!hint.contains("What is observably true"), "{hint}");

    let out = run(ja.path(), &["briefs", "get", "add-login", "--json"]);
    let json: Value = serde_json::from_str(&stdout(&out)).unwrap();
    let empty = json["data"]["emptySections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "outcome")
        .unwrap_or_else(|| panic!("{json}"));
    assert_eq!(empty["heading"], "Desired outcome", "{json}");
    assert!(
        empty["guidance"].as_str().unwrap().contains("出荷後に"),
        "{json}"
    );
}

/// authoring.brief-check.27: `language: 日本語` is not a language tag.
#[test]
fn authoring_brief_check_27_a_language_that_is_not_a_tag_is_refused() {
    let dir = TempDir::new().unwrap();
    let out = run(
        dir.path(),
        &["init", "--no-harness", "--language", "日本語"],
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(
        !dir.path().join("canon.yaml").exists(),
        "nothing is written on a refused tag"
    );
    ok(dir.path(), &["init", "--no-harness", "--language", "ja"]);
    assert!(
        std::fs::read_to_string(dir.path().join("canon.yaml"))
            .unwrap()
            .contains("language: ja")
    );
}

/// authoring.brief-check.28: weak and redundant phrases are
/// `prose.ja-wording`; the same phrase in a code span is not.
#[test]
fn authoring_brief_check_28_a_weak_or_redundant_phrase_is_reported_outside_code_spans() {
    let clean = ja_brief(JA_INTENT, JA_DETAIL, "なし。");
    assert_eq!(rules(&judged(Some("ja"), &clean)), Vec::<String>::new());

    let redundant = swap(
        &clean,
        "主催者が時間を選ぶあいだ、参加者の予定を表示する。",
        "主催者は参加者の予定を表示することができる。",
    );
    let report = judged(Some("ja"), &redundant);
    let found = hits(&report, "prose.ja-wording");
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["section"], "intent");
    assert_eq!(found[0]["matched"], "することができる");

    let weak = swap(
        &clean,
        "主催者が時間を選ぶあいだ、参加者の予定を表示する。",
        "主催者が時間を選ぶあいだ、参加者の予定が表示されるかもしれない。",
    );
    let found = judged(Some("ja"), &weak);
    assert_eq!(
        hits(&found, "prose.ja-wording")[0]["matched"],
        "かもしれない"
    );

    let in_code = swap(
        &clean,
        "主催者が時間を選ぶあいだ、参加者の予定を表示する。",
        "文言 `することができる` は変更しない。",
    );
    let report = judged(Some("ja"), &in_code);
    assert!(hits(&report, "prose.ja-wording").is_empty(), "{report}");
}

/// authoring.brief-check.29: a section that mixes the plain and the polite
/// style reports the sentences of the smaller style.
#[test]
fn authoring_brief_check_29_a_section_mixing_plain_and_polite_reports_the_smaller_style() {
    let mixed = ja_brief(
        "保存する。結果を表示する。設定を変更します。",
        JA_DETAIL,
        "なし。",
    );
    let report = judged(Some("ja"), &mixed);
    let found = hits(&report, "prose.ja-ending");
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["section"], "intent");
    assert_eq!(found[0]["excerpt"], "設定を変更します。");
    assert_eq!(found[0]["matched"], "ます");

    // A tie reports the polite sentence.
    let tie = ja_brief("保存する。設定を変更します。", JA_DETAIL, "なし。");
    let found = judged(Some("ja"), &tie);
    let found = hits(&found, "prose.ja-ending");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["excerpt"], "設定を変更します。");

    // The majority style is the polite one: the plain sentence is reported.
    let polite_majority = ja_brief(
        "保存します。表示します。設定を変更する。",
        JA_DETAIL,
        "なし。",
    );
    let found = judged(Some("ja"), &polite_majority);
    let found = hits(&found, "prose.ja-ending");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["excerpt"], "設定を変更する。");

    // A section in one style passes, whichever style it is, and each section is judged alone.
    let polite_only = ja_brief(
        "保存します。結果を表示します。設定を変更します。",
        "予定の描画では、重なる予定を結合します。 ==**予定の題名は描画しません。**==",
        "なし。",
    );
    let report = judged(Some("ja"), &polite_only);
    assert!(hits(&report, "prose.ja-ending").is_empty(), "{report}");

    // A list item without a predicate is a fragment and is not judged.
    let fragments = ja_brief(
        "保存します。結果を表示します。\n\n- 設定の保存\n- 結果の表示",
        JA_DETAIL,
        "なし。",
    );
    let report = judged(Some("ja"), &fragments);
    assert!(hits(&report, "prose.ja-ending").is_empty(), "{report}");
}

/// authoring.brief-check.30: `。` ends a sentence with no space after it,
/// and the sentence limit is 100 characters.
#[test]
fn authoring_brief_check_30_sentences_split_at_full_width_stops_and_are_limited_to_100_characters()
{
    let joined = format!(
        "{}{}",
        "一つ目を保存する。二つ目を保存する。三つ目を保存する。",
        "四つ目を保存する。五つ目を保存する。六つ目を保存する。"
    );
    let report = judged(
        Some("ja"),
        &ja_brief(
            JA_INTENT,
            &format!("{joined} ==**予定の題名は描画しない。**=="),
            "なし。",
        ),
    );
    let paragraph = hits(&report, "prose.paragraph-length");
    assert_eq!(paragraph.len(), 1, "{report}");
    assert!(
        paragraph[0]["hint"]
            .as_str()
            .unwrap()
            .contains("7 sentences"),
        "six sentences and the key sentence: {report}"
    );

    let sentence = |chars: usize| format!("{}を表示する。", "ア".repeat(chars - 6));
    for (chars, reported) in [(100, false), (101, true)] {
        let detail = format!("{} ==**予定の題名は描画しない。**==", sentence(chars));
        let report = judged(Some("ja"), &ja_brief(JA_INTENT, &detail, "なし。"));
        let long = hits(&report, "prose.sentence-length");
        assert_eq!(long.len(), usize::from(reported), "{chars}: {report}");
        if reported {
            assert_eq!(long[0]["section"], "detail");
            assert!(
                long[0]["hint"]
                    .as_str()
                    .unwrap()
                    .contains("101 characters; threshold 100"),
                "{report}"
            );
        }
    }

    // The section budget counts characters with the Korean numbers: Intent holds 400.
    let long_intent = "予定を表示する。".repeat(51);
    let report = judged(Some("ja"), &ja_brief(&long_intent, JA_DETAIL, "なし。"));
    let budget = hits(&report, "prose.length");
    assert_eq!(budget.len(), 1, "{report}");
    assert!(
        budget[0]["hint"].as_str().unwrap().contains("budget 400"),
        "{report}"
    );
}

/// authoring.brief-check.31: `なし`, `特になし` and `該当なし` are a none
/// answer: Questions with one of them has nothing to clarify.
#[test]
fn authoring_brief_check_31_a_japanese_none_answer_counts_as_the_answer() {
    let steps = |text: &str| -> Vec<String> {
        let dir = repo_with_change(Some("ja"));
        write_brief(dir.path(), text);
        let out = run(dir.path(), &["briefs", "get", "add-login", "--json"]);
        let json: Value = serde_json::from_str(&stdout(&out)).unwrap();
        json["data"]["next"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["step"].as_str().unwrap().to_string())
            .collect()
    };
    for none in ["なし。", "特になし。", "該当なし。"] {
        let steps = steps(&ja_brief(JA_INTENT, JA_DETAIL, none));
        assert!(!steps.contains(&"clarify".to_string()), "{none}: {steps:?}");
    }
    let open = steps(&ja_brief(JA_INTENT, JA_DETAIL, "- 保存先が未定である。"));
    assert!(open.contains(&"clarify".to_string()), "{open:?}");
}

/// authoring.brief-check.32: a brief written in Japanese in a repo with no
/// `language:` is detected as `ja` and gets the Japanese rules.
#[test]
fn authoring_brief_check_32_a_brief_in_japanese_with_no_language_gets_the_japanese_rules() {
    let dir = repo_with_change(None);
    write_brief(dir.path(), &ja_brief(JA_INTENT, JA_DETAIL, "なし。"));
    let (code, report) = check(dir.path());
    assert_eq!(
        (
            code,
            report["language"].as_str(),
            report["languageSource"].as_str()
        ),
        (0, Some("ja"), Some("detected")),
        "{report}"
    );
    assert_eq!(rules(&report), Vec::<String>::new(), "{report}");
    assert!(
        stdout(&run(dir.path(), &["briefs", "check", "add-login"]))
            .contains("language: ja (detected)")
    );

    // Every list answers here: wording, ending, and the shared ids.
    let text = swap(
        &ja_brief(JA_INTENT, JA_DETAIL, "なし。"),
        "主催者が時間を選ぶあいだ、参加者の予定を表示する。",
        "したがって、主催者の予定は2026年12月15日に決定しました。非常に重要であるだろう。",
    );
    let report = judged(None, &text);
    let found = rules_in(&report, "intent");
    for rule in [
        "prose.connective",
        "prose.decision-history",
        "prose.degree",
        "prose.evaluative",
        "prose.ja-wording",
        "prose.ja-ending",
    ] {
        assert!(found.contains(&rule.to_string()), "{rule}: {found:?}");
    }
}

/// authoring.brief-check.33: in a Japanese brief a section written in
/// Korean is judged by the Korean rules.
#[test]
fn authoring_brief_check_33_a_korean_section_of_a_japanese_brief_gets_the_korean_rules() {
    let text = ja_brief(
        JA_INTENT,
        JA_DETAIL,
        "- 조직 밖 초대 대상자의 캘린더 공유 기본값을 정해야 합니다.",
    );
    let report = judged(None, &text);
    assert_eq!(report["language"], "ja", "{report}");
    assert_eq!(
        rules_in(&report, "questions"),
        ["prose.ko-ending"],
        "{report}"
    );
    assert!(rules_in(&report, "intent").is_empty(), "{report}");
}

// ─────────────────────────────── brief.codecite (0.62, F5) ───────────────────────────────

const CITATION: &str = "prose.code-citation";
const STRAY: &str = "brief.stray-heading";
/// The last line of the good English brief's step detail.
const DETAIL_END: &str = "- The organizer's pick is saved as usual.";

/// The good English brief with `lines` at the end of its step detail.
fn with_detail(lines: &str) -> String {
    swap(
        &fixture("good-en-cobalt.md"),
        DETAIL_END,
        &format!("{DETAIL_END}\n{lines}"),
    )
}

/// `text` with the line that lists `names`, under Out of scope.
fn listing(text: &str, names: &str) -> String {
    swap(
        text,
        "Recurring meetings.",
        &format!("Recurring meetings.\n\nUser names: {names}"),
    )
}

/// `briefs check` of `text` in a fresh repo.
fn checked(text: &str) -> (i32, Value) {
    let dir = repo_with_change(None);
    write_brief(dir.path(), text);
    check(dir.path())
}

/// `(section, matched)` of each code citation, in file order.
fn cites(report: &Value) -> Vec<(&str, &str)> {
    hits(report, CITATION)
        .into_iter()
        .map(|f| {
            (
                f["section"].as_str().unwrap_or("brief"),
                f["matched"].as_str().unwrap(),
            )
        })
        .collect()
}

/// The heading of each stray-heading finding, in file order.
fn strays(report: &Value) -> Vec<&str> {
    hits(report, STRAY)
        .into_iter()
        .map(|f| f["excerpt"].as_str().unwrap())
        .collect()
}

fn read_brief(repo: &Path) -> String {
    std::fs::read_to_string(repo.join(".canon/changes/add-login/brief.md")).unwrap()
}

/// Makes `repo` a git work tree with one commit, which an approval and the ship judgement read.
fn git_seed(repo: &Path) {
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("spawn git");
        assert!(out.status.success(), "git {args:?}: {}", stderr(&out));
    }
}

fn approve(repo: &Path) {
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
}

/// The `data` of `briefs get add-login --json`, with `extra` arguments.
fn get(repo: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["briefs", "get", "add-login", "--json"];
    args.extend(extra);
    let json: Value = serde_json::from_str(&stdout(&ok(repo, &args))).unwrap();
    json["data"].clone()
}

/// One more version of subject `demo`, `shipped` with `add-login` on its change list, as a move to shipped leaves it.
fn plant_shipped(repo: &Path) {
    use sha2::Digest as _;
    let dir = repo.join(".canon/ledger/kind=subject");
    let mut version = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            serde_json::from_str::<Value>(&text).unwrap()
        })
        .max_by_key(|version| version["at"].as_str().map(str::to_string))
        .expect("the subject has a version");
    version["status"] = "shipped".into();
    version["at"] = chrono::Utc::now()
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
        .into();
    version["change_ids"] = serde_json::json!(["add-login"]);
    canon_model::envelope_check::seal_record(canon_model::RecordKind::Subject, &mut version)
        .unwrap();
    let name: String = sha2::Sha256::digest(serde_json::to_vec(&version).unwrap())
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::fs::write(
        dir.join(format!("demo_{name}.json")),
        serde_json::to_string_pretty(&version).unwrap(),
    )
    .unwrap();
}

/// brief.codecite.01 (F5): a data file with a directory blocks until the `User names:` line lists it.
#[test]
fn brief_codecite_01_a_listed_export_path_passes_and_an_unlisted_one_blocks() {
    let text = with_detail("- The organizer can export the preview to exports/weekly/busy.csv.");
    let (code, report) = checked(&text);
    assert_eq!(code, 1, "{report}");
    assert_eq!(
        cites(&report),
        [("detail", "exports/weekly/busy.csv")],
        "{report}"
    );
    assert_eq!(hits(&report, CITATION)[0]["level"], "error");

    let (code, report) = checked(&listing(&text, "`exports/weekly/busy.csv`"));
    assert_eq!(code, 0, "{report}");
    assert!(cites(&report).is_empty(), "{report}");
}

/// brief.codecite.02 (F5, failure path): a snake-case column in a fenced block blocks.
#[test]
fn brief_codecite_02_a_snake_case_column_in_a_fenced_block_blocks() {
    let (code, report) = checked(&with_detail("\n```sql\nbusy_from\n```"));
    assert_eq!(code, 1, "{report}");
    assert_eq!(cites(&report), [("detail", "busy_from")], "{report}");
}

/// brief.codecite.03 (F5, failure path): a waive of the rule on a draft is invalid and clears nothing.
#[test]
fn brief_codecite_03_a_waive_on_a_draft_is_invalid_and_clears_nothing() {
    for (lines, cited) in [
        (
            "- The organizer can export the preview to exports/weekly/busy.csv.",
            "exports/weekly/busy.csv",
        ),
        ("\n```sql\nbusy_from\n```", "busy_from"),
    ] {
        let text = waive(
            &with_detail(lines),
            CITATION,
            "detail",
            "quoted from the ticket",
            None,
        );
        let (code, report) = checked(&text);
        assert_eq!(code, 1, "{report}");
        assert_eq!(cites(&report), [("detail", cited)], "{report}");
        assert_eq!(hits(&report, "brief.waiver-invalid").len(), 1, "{report}");
        assert_eq!(report["waivers"], serde_json::json!([]), "{report}");
    }
}

/// brief.codecite.04 (F5, failure path): a path with a directory and a programming-language extension is never listable.
#[test]
fn brief_codecite_04_a_listed_program_source_path_still_blocks() {
    let text = with_detail("- The preview is drawn by src/calendar/blocks.ts.");
    let (code, report) = checked(&listing(&text, "src/calendar/blocks.ts"));
    assert_eq!(code, 1, "{report}");
    assert_eq!(
        cites(&report),
        [
            ("detail", "src/calendar/blocks.ts"),
            ("out-of-scope", "src/calendar/blocks.ts")
        ],
        "the line that lists it cites it too: {report}"
    );
}

/// brief.codecite.05 (F5, failure path): a path with a line number is never listable, though the path alone is.
#[test]
fn brief_codecite_05_a_path_with_a_line_number_is_never_listed() {
    let text = with_detail("- The log names exports/busy.csv:12.");
    let (code, report) = checked(&listing(&text, "exports/busy.csv, exports/busy.csv:12"));
    assert_eq!(code, 1, "{report}");
    assert_eq!(
        cites(&report),
        [
            ("detail", "exports/busy.csv:12"),
            ("out-of-scope", "exports/busy.csv:12")
        ],
        "{report}"
    );
}

/// brief.codecite.06 (F5): an approved brief that cites code passes and its waive stays valid; once an edit voids the
/// approval the whole brief answers for it.
#[test]
fn brief_codecite_06_an_approved_citing_brief_passes_and_its_waive_stays_valid() {
    let dir = repo_with_change(None);
    let repo = dir.path();
    let text = waive(
        &with_detail("- The preview is drawn by `BusyGrid.paint()`."),
        CITATION,
        "detail",
        "quoted from the ticket",
        None,
    );
    write_brief(repo, &text);
    support::seed_approved_change_state(repo, "add-login", &text);
    let (code, report) = check(repo);
    assert_eq!(
        (code, report["approved"].as_bool()),
        (0, Some(true)),
        "{report}"
    );
    assert!(cites(&report).is_empty(), "{report}");
    assert!(hits(&report, "brief.waiver-invalid").is_empty(), "{report}");
    assert_eq!(report["waivers"][0]["applied"], true, "{report}");

    write_brief(
        repo,
        &swap(&text, "within two seconds", "within three seconds"),
    );
    let (code, report) = check(repo);
    assert_eq!(code, 1, "{report}");
    assert_eq!(cites(&report), [("detail", "BusyGrid.paint()")], "{report}");
    assert_eq!(hits(&report, "brief.waiver-invalid").len(), 1, "{report}");
}

/// brief.codecite.07 (F5): a shipped brief skips the code-citation and stray-heading blockers, its approval void or not.
#[test]
fn brief_codecite_07_a_shipped_brief_skips_the_draft_blockers() {
    let dir = repo_with_change(None);
    let repo = dir.path();
    git_seed(repo);
    write_brief(repo, &fixture("good-en-cobalt.md"));
    approve(repo);
    let edited = swap(
        &read_brief(repo),
        "## Intent",
        "## Rollout\n\nEveryone.\n\n## Intent",
    );
    let edited = swap(
        &edited,
        DETAIL_END,
        &format!("{DETAIL_END}\n- The preview is drawn by `BusyGrid.paint()`."),
    );
    // A person approved it: only a changed scope voids that.
    let edited = swap(&edited, "Recurring meetings.", "Recurring meetings, rooms.");
    write_brief(repo, &edited);
    let (_, report) = check(repo);
    assert_eq!(cites(&report), [("detail", "BusyGrid.paint()")], "{report}");
    assert_eq!(strays(&report), ["## Rollout"], "{report}");

    plant_shipped(repo);
    let (_, report) = check(repo);
    assert_eq!(
        report["approved"], false,
        "the approval stays void: {report}"
    );
    assert!(
        cites(&report).is_empty() && strays(&report).is_empty(),
        "{report}"
    );
}

/// brief.codecite.08 (F5): canon's own file names, settings keys, error codes and option keys pass unlisted.
#[test]
fn brief_codecite_08_canon_names_pass_unlisted() {
    let text = with_detail(
        "- Run `canon briefs check` and read canon.yaml and .canon/changes/add-login/brief.md.\n- With briefs.require_refs on, a stale approval answers BRIEF_APPROVAL_STALE and takes `planDigest`.\n- The tide.require_refs switch stays off.",
    );
    let (code, report) = checked(&text);
    assert_eq!(code, 1, "{report}");
    assert_eq!(
        cites(&report),
        [("detail", "tide.require_refs")],
        "only the name that is not canon's: {report}"
    );
}

/// brief.codecite.09 (F5): a plain camel-case word passes; with parentheses, or in code, it blocks.
#[test]
fn brief_codecite_09_plain_camel_case_passes_and_a_call_blocks() {
    let text = with_detail(
        "- The organizer connects GitHub to the picker.\n- The picker keeps holdTimer running.\n- The picker then calls holdTimer() once.\n- The `slotPicker` label stays.",
    );
    let (code, report) = checked(&text);
    assert_eq!(code, 1, "{report}");
    assert_eq!(
        cites(&report),
        [("detail", "holdTimer()"), ("detail", "slotPicker")],
        "{report}"
    );
}

/// brief.codecite.10 (F5): comments, table cells, out of scope, the header (`#` title and `Source:`) and
/// `## Materials` are all judged; `Source:` and `## Materials` allow line-number-free design/research docs and
/// governance IDs while blocking code files, functions, line numbers and table/code identifiers.
#[test]
fn brief_codecite_10_every_part_including_header_and_materials_is_judged() {
    let text = swap(
        &with_detail("\n| Column | Meaning |\n|---|---|\n| busy_from | when |"),
        "# Shared calendar: busy-time preview\n",
        "# Shared calendar: busy-time preview\n\nSource: [Design](docs/system/02-calendar.md#preview), `docs/system/02-calendar.md:42`, dir_a1b2c3d4e5f6\n\nTracks the invite_row state.\n",
    );
    let text = swap(
        &text,
        "## Desired outcome",
        "<!-- see slot_picker -->\n\n## Desired outcome",
    );
    let text = swap(
        &text,
        "Recurring meetings.",
        "Recurring meetings, not the rrule_parser.\n\n## Materials\n\n- [Design chapter](docs/system/12-ports.md#dock-revoke) and GT-100 and DOC-001#R1.\n- src/calendar/blocks.ts:42 and `materials_only` and 02-architecture.md 984행",
    );
    let (code, report) = checked(&text);
    assert_eq!(code, 1, "{report}");
    assert_eq!(
        cites(&report),
        [
            ("brief", "docs/system/02-calendar.md:42"),
            ("brief", "invite_row"),
            ("intent", "slot_picker"),
            ("detail", "busy_from"),
            ("out-of-scope", "rrule_parser"),
            (
                "materials",
                "src/calendar/blocks.ts:42, materials_only, 02-architecture.md 984행"
            ),
        ],
        "{report}"
    );
}

/// Already-approved briefs that contain code citations or line numbers in `## Materials` or `Source:`
/// keep passing without re-asking approval.
#[test]
fn brief_codecite_17_approved_brief_with_materials_code_citations_stays_clean() {
    let dir = repo_with_change(None);
    let repo = dir.path();
    let text = format!(
        "{}\n## Materials\n\n- src/calendar/blocks.ts:42 and `user_sessions` and 02-architecture.md 984행\n",
        swap(
            &fixture("good-en-cobalt.md"),
            "## Intent",
            "Source: docs/system/02-calendar.md:12\n\n## Intent",
        )
    );
    write_brief(repo, &text);
    support::seed_approved_change_state(repo, "add-login", &text);
    let (code, report) = check(repo);
    assert_eq!(
        (code, report["approved"].as_bool()),
        (0, Some(true)),
        "{report}"
    );
    assert!(cites(&report).is_empty(), "{report}");
}

/// brief.codecite.11 (F5, failure path): a `##` heading no contract section holds blocks a draft and takes no waive; one
/// the repository requires is a section.
#[test]
fn brief_codecite_11_a_stray_heading_blocks_and_takes_no_waive() {
    let text = swap(
        &fixture("good-en-cobalt.md"),
        "## Intent",
        "## Notes\n\nScratch.\n\n## Intent",
    );
    // Inside a section a `##` heading is that section's text; under Materials it is in no contract section.
    let text = swap(
        &text,
        "Recurring meetings.",
        "Recurring meetings.\n\n## Rollout\n\nEveryone at once.\n\n## Materials\n\n## Links\n\nNone.",
    );
    let dir = repo_with_change(None);
    write_brief(
        dir.path(),
        &waive(&text, STRAY, "brief", "draft notes", None),
    );
    let (code, report) = check(dir.path());
    assert_eq!(code, 1, "{report}");
    assert_eq!(strays(&report), ["## Notes", "## Links"], "{report}");
    assert_eq!(hits(&report, "brief.waiver-invalid").len(), 1, "{report}");

    let config = dir.path().join("canon.yaml");
    let mut yaml = std::fs::read_to_string(&config).unwrap();
    yaml.push_str("\nbriefs:\n  require_refs:\n    conditional:\n      - id: extra\n        when_touches: [\"infra/**\"]\n        required_sections: [Links]\n");
    std::fs::write(&config, yaml).unwrap();
    write_brief(dir.path(), &text);
    let (_, report) = check(dir.path());
    assert_eq!(strays(&report), ["## Notes"], "{report}");
}

/// brief.codecite.12 (F5): a product written like a file blocks until listed.
#[test]
fn brief_codecite_12_a_file_like_product_blocks_until_listed() {
    let text = with_detail("- The invitee page is served by Node.js.");
    let (code, report) = checked(&text);
    assert_eq!(code, 1, "{report}");
    assert_eq!(cites(&report), [("detail", "Node.js")], "{report}");

    let (code, report) = checked(&listing(&text, "Node.js"));
    assert_eq!(code, 0, "{report}");
    assert!(cites(&report).is_empty(), "{report}");
}

/// brief.codecite.13 (F5, failure path): one `User names:` line of a contract section lists names; a second line, or one
/// above the first section, lists nothing.
#[test]
fn brief_codecite_13_only_one_user_names_line_lists_names() {
    let text = with_detail("- The page is served by Node.js and App.js.\n\nUser names: Node.js");
    let (_, report) = checked(&listing(&text, "App.js"));
    assert_eq!(
        cites(&report),
        [("detail", "App.js"), ("out-of-scope", "App.js")],
        "{report}"
    );

    let above = swap(
        &with_detail("- The page is served by Node.js."),
        "## Intent",
        "User names: Node.js\n\n## Intent",
    );
    let (_, report) = checked(&above);
    assert_eq!(
        cites(&report),
        [("brief", "Node.js"), ("detail", "Node.js")],
        "{report}"
    );
}

/// brief.codecite.14 (F5): `briefs get --body` prints the contract's digest, the one the approval then records.
#[test]
fn brief_codecite_14_the_body_digest_is_the_contracts_and_the_approval_records_it() {
    let dir = repo_with_change(None);
    let repo = dir.path();
    git_seed(repo);
    let text = fixture("good-en-cobalt.md");
    let digest_of = |text: &str| {
        write_brief(repo, text);
        get(repo, &["--body"])["digest"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let digest = digest_of(&text);
    assert_eq!(
        digest_of(&format!("{text}\n## Materials\n\n- The first sketch.\n")),
        digest
    );
    assert_ne!(
        digest_of(&swap(&text, "within two seconds", "within three seconds")),
        digest
    );

    write_brief(repo, &text);
    approve(repo);
    let approved = read_brief(repo);
    assert!(
        approved.contains(&format!("(brief {digest})")),
        "{approved}"
    );
}

/// brief.codecite.15 (F2): `briefs get` of a brief edited after its approval names the changed sections, until restored.
#[test]
fn brief_codecite_15_briefs_get_names_the_changed_contract() {
    let dir = repo_with_change(None);
    let repo = dir.path();
    git_seed(repo);
    write_brief(repo, &fixture("good-en-cobalt.md"));
    approve(repo);
    let approved = read_brief(repo);
    write_brief(
        repo,
        &swap(&approved, "within two seconds", "within three seconds"),
    );
    let shown = get(repo, &[]);
    assert_eq!(shown["state"], "changed-since-approval", "{shown}");
    assert_eq!(
        shown["changedContract"],
        serde_json::json!({ "kind": false, "sections": ["User flow"] }),
        "{shown}"
    );
    assert!(shown.get("unrecoverable").is_none(), "{shown}");
    let human = stdout(&ok(repo, &["briefs", "get", "add-login"]));
    assert!(human.contains("changed: User flow"), "{human}");

    write_brief(repo, &approved);
    let shown = get(repo, &[]);
    assert_eq!(shown["state"], "approved", "{shown}");
    assert!(shown.get("changedContract").is_none(), "{shown}");
}
