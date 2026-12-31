//! The report formats: JUnit, Cucumber and Swift Testing read into cases.

use super::ReportCase;
use crate::evidence_attach::CaseFile;
use canon_model::ReportOutcome;
use quick_xml::events::BytesStart;
use quick_xml::events::Event;
use std::borrow::Cow;
use std::sync::LazyLock;

/// Why a test report could not be read into cases.
#[derive(Debug, thiserror::Error)]
pub enum ReportParseError {
    /// JUnit: the XML itself is malformed.
    #[error(transparent)]
    Xml(#[from] quick_xml::Error),
    /// JUnit: text that is not valid in its declared encoding.
    #[error(transparent)]
    XmlEncoding(#[from] quick_xml::encoding::EncodingError),
    /// JUnit: a malformed attribute.
    #[error(transparent)]
    XmlAttribute(#[from] quick_xml::events::attributes::AttrError),
    /// JUnit: `<testcase>` never closed.
    #[error("unterminated <testcase>")]
    UnterminatedTestcase,
    /// JUnit: no `<testcase>` at all.
    #[error("no <testcase> element")]
    NoTestcase,
    /// JUnit: a `<testcase>` without `name`.
    #[error("a <testcase> has no name")]
    UnnamedTestcase,
    /// Cucumber: not JSON.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// Cucumber: JSON that is not a list of features.
    #[error("the top level is not an array of features")]
    NotFeatureArray,
    /// Cucumber: no scenario element at all.
    #[error("no scenario element")]
    NoScenario,
    /// Cucumber: an embedding whose data is not base64.
    #[error("an embedding of a {key} item is not valid base64: {source}")]
    Base64 {
        key: &'static str,
        #[source]
        source: base64::DecodeError,
    },
    /// Swift Testing: a line that is not JSON.
    #[error("line {line}: {source}")]
    JsonLine {
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    /// Swift Testing: a record without `payload`.
    #[error("line {line}: a record without a payload")]
    NoPayload { line: usize },
    /// Swift Testing: a `test` record without `id`.
    #[error("line {line}: a test without an id")]
    NoTestId { line: usize },
    /// Swift Testing: a test with neither `displayName` nor `name`.
    #[error("line {line}: test `{id}` has no name")]
    NoTestName { line: usize, id: String },
    /// Swift Testing: no `function` test record.
    #[error("no test record of kind `function`")]
    NoFunction,
    /// Swift Testing: no declared test ran.
    #[error("no test ran (no testStarted or testSkipped event names a declared test)")]
    NothingRan,
}

/// `report` without the `hostname` attribute of its suites, which names the machine the tests ran on: every other byte
/// as it is, and borrowed when there is no such attribute. `report` is XML that [`parse_junit`] reads.
pub(crate) fn without_hostname(report: &str) -> Cow<'_, str> {
    static ATTRIBUTE: LazyLock<regex::Regex> = LazyLock::new(|| {
        // One whole attribute at a time, so no text of another value is taken for a name.
        regex::Regex::new(r#"\s+([^\s=/<>]+)\s*=\s*(?:"[^"]*"|'[^']*')"#)
            .expect("the attribute pattern is valid")
    });
    if !report.contains("hostname") {
        return Cow::Borrowed(report);
    }
    // The reader counts its positions from after a byte order mark.
    let body = report.strip_prefix('\u{feff}').unwrap_or(report);
    let mark = report.len() - body.len();
    let mut reader = quick_xml::Reader::from_str(body);
    let (mut kept, mut copied, mut start) = (String::new(), 0, 0);
    while let Ok(event) = reader.read_event() {
        let Ok(end) = usize::try_from(reader.buffer_position()) else {
            break;
        };
        match event {
            Event::Start(e) | Event::Empty(e)
                if matches!(e.local_name().as_ref(), "testsuite" | "testsuites") =>
            {
                for attribute in ATTRIBUTE.captures_iter(&body[start..end]) {
                    if &attribute[1] == "hostname" {
                        let whole = attribute.get(0).expect("a match has a whole");
                        kept.push_str(&report[copied..mark + start + whole.start()]);
                        copied = mark + start + whole.end();
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        start = end;
    }
    if copied == 0 {
        return Cow::Borrowed(report);
    }
    kept.push_str(&report[copied..]);
    Cow::Owned(kept)
}

/// Parse JUnit XML: every `<testcase>`, failed when it holds `<failure>`
/// or `<error>`, skipped when it holds `<skipped>`, passed otherwise.
pub fn parse_junit(text: &str) -> Result<Vec<ReportCase>, ReportParseError> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut cases = Vec::new();
    let mut open: Option<ReportCase> = None;
    let mut suite_files: Vec<Option<String>> = Vec::new();
    // The text of the open case's `<system-out>`, where Playwright's
    // reporter writes one `[[ATTACHMENT|<path>]]` line per attachment.
    let mut system_out: Option<String> = None;
    loop {
        match reader.read_event()? {
            Event::Start(e) if e.local_name().as_ref() == "testsuite" => {
                let own = xml_attr(&e, "file")?;
                let inherited = if own.is_empty() {
                    suite_files.last().and_then(Clone::clone)
                } else {
                    Some(own)
                };
                suite_files.push(inherited);
            }
            Event::End(e) if e.local_name().as_ref() == "testsuite" => {
                suite_files.pop();
            }
            Event::Start(e) if e.local_name().as_ref() == "testcase" => {
                let suite_file = suite_files.last().and_then(|s| s.as_deref());
                open = Some(testcase(&e, suite_file)?);
            }
            Event::Empty(e) if e.local_name().as_ref() == "testcase" => {
                let suite_file = suite_files.last().and_then(|s| s.as_deref());
                cases.push(testcase(&e, suite_file)?);
            }
            Event::Start(e) if e.local_name().as_ref() == "system-out" && open.is_some() => {
                system_out = Some(String::new());
            }
            Event::Text(t) => {
                if let Some(buffer) = system_out.as_mut() {
                    buffer.push_str(&t);
                }
            }
            Event::CData(c) => {
                if let Some(buffer) = system_out.as_mut() {
                    buffer.push_str(&c);
                }
            }
            Event::GeneralRef(r) => {
                if let Some(buffer) = system_out.as_mut() {
                    if let Some(c) = r.resolve_char_ref()? {
                        buffer.push(c);
                    } else {
                        match r.as_ref() {
                            "amp" => buffer.push('&'),
                            "lt" => buffer.push('<'),
                            "gt" => buffer.push('>'),
                            "quot" => buffer.push('"'),
                            "apos" => buffer.push('\''),
                            _ => {}
                        }
                    }
                }
            }
            Event::End(e) if e.local_name().as_ref() == "system-out" => {
                if let (Some(text), Some(case)) = (system_out.take(), open.as_mut()) {
                    case.attachments.extend(attachment_lines(&text));
                }
            }
            Event::Start(e) | Event::Empty(e) => {
                if let Some(case) = open.as_mut() {
                    match e.local_name().as_ref() {
                        "failure" | "error" => case.outcome = ReportOutcome::Failed,
                        "skipped" if case.outcome != ReportOutcome::Failed => {
                            case.outcome = ReportOutcome::Skipped;
                        }
                        _ => {}
                    }
                }
            }
            Event::End(e) if e.local_name().as_ref() == "testcase" => {
                if let Some(case) = open.take() {
                    cases.push(case);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if open.is_some() {
        return Err(ReportParseError::UnterminatedTestcase);
    }
    if cases.is_empty() {
        return Err(ReportParseError::NoTestcase);
    }
    Ok(cases)
}

/// The `[[ATTACHMENT|<path>]]` lines of one `<system-out>`.
fn attachment_lines(text: &str) -> Vec<CaseFile> {
    text.lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("[[ATTACHMENT|")?
                .strip_suffix("]]")
        })
        .filter(|path| !path.is_empty())
        .map(|path| CaseFile::Path(path.to_string()))
        .collect()
}

fn xml_attr(e: &BytesStart<'_>, name: &str) -> Result<String, ReportParseError> {
    match e.try_get_attribute(name)? {
        Some(a) => Ok(a
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map(std::borrow::Cow::into_owned)?),
        None => Ok(String::new()),
    }
}

fn testcase(e: &BytesStart<'_>, suite_file: Option<&str>) -> Result<ReportCase, ReportParseError> {
    let name = xml_attr(e, "name")?;
    if name.is_empty() {
        return Err(ReportParseError::UnnamedTestcase);
    }
    let group = xml_attr(e, "classname")?;
    let own_file = xml_attr(e, "file")?;
    let source_file = if !own_file.is_empty() {
        Some(own_file)
    } else if let Some(sf) = suite_file.filter(|s| !s.is_empty()) {
        Some(sf.to_string())
    } else if !group.is_empty() {
        Some(group.clone())
    } else {
        None
    };
    Ok(ReportCase {
        name,
        group,
        tags: Vec::new(),
        attachments: Vec::new(),
        outcome: ReportOutcome::Passed,
        source_file,
    })
}

/// Parse Cucumber JSON: every scenario element; failed when any step or
/// hook (including its feature's preceding Background) failed, skipped
/// when any is skipped/pending/undefined/ambiguous or nothing ran.
pub fn parse_cucumber(text: &str) -> Result<Vec<ReportCase>, ReportParseError> {
    let features: serde_json::Value = serde_json::from_str(text)?;
    let features = features
        .as_array()
        .ok_or(ReportParseError::NotFeatureArray)?;
    let mut cases = Vec::new();
    for feature in features {
        let group = feature
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let uri = feature
            .get("uri")
            .and_then(|v| v.as_str())
            .map(|u| u.strip_prefix("file:").unwrap_or(u).trim())
            .filter(|u| !u.is_empty())
            .map(str::to_string);
        let mut background: Option<(ReportOutcome, Vec<CaseFile>)> = None;
        for element in feature
            .get("elements")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            let outcome = element_outcome(element);
            let files = element_embeddings(element)?;
            if element.get("type").and_then(|v| v.as_str()) == Some("background") {
                background = Some((outcome, files));
                continue;
            }
            let (outcome, attachments) = match background.take() {
                Some((before, mut earlier)) => {
                    earlier.extend(files);
                    (worse(before, outcome), earlier)
                }
                None => (outcome, files),
            };
            let name = element
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let tags = element
                .get("tags")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|t| t.get("name").and_then(|n| n.as_str()))
                .map(|t| t.trim_start_matches('@').to_string())
                .collect();
            cases.push(ReportCase {
                name,
                group: group.clone(),
                tags,
                outcome,
                attachments,
                source_file: uri.clone(),
            });
        }
    }
    if cases.is_empty() {
        return Err(ReportParseError::NoScenario);
    }
    Ok(cases)
}

/// The embeddings of a Cucumber element's hooks and steps (`embeddings`,
/// or the newer `attachments`): base64 `data` with a `mime_type`
/// (`mimeType`, `media_type`, `media.type`); a `body` whose
/// `contentEncoding` is `IDENTITY` is the bytes as written.
fn element_embeddings(element: &serde_json::Value) -> Result<Vec<CaseFile>, ReportParseError> {
    use base64::Engine;

    let mut files = Vec::new();
    for key in ["before", "steps", "after"] {
        for item in element
            .get(key)
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            for list in ["embeddings", "attachments"] {
                for embedding in item
                    .get(list)
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                {
                    let text = ["data", "body"]
                        .iter()
                        .find_map(|k| embedding.get(*k).and_then(|v| v.as_str()))
                        .unwrap_or_default();
                    if text.is_empty() {
                        continue;
                    }
                    let mime = ["mime_type", "mimeType", "media_type", "mediaType"]
                        .iter()
                        .find_map(|k| embedding.get(*k).and_then(|v| v.as_str()))
                        .or_else(|| embedding.pointer("/media/type").and_then(|v| v.as_str()))
                        .unwrap_or_default()
                        .to_string();
                    let identity = ["contentEncoding", "content_encoding"]
                        .iter()
                        .find_map(|k| embedding.get(*k).and_then(|v| v.as_str()))
                        .is_some_and(|e| e.eq_ignore_ascii_case("identity"));
                    let bytes = if identity {
                        text.as_bytes().to_vec()
                    } else {
                        let compact: String = text.split_whitespace().collect();
                        base64::engine::general_purpose::STANDARD
                            .decode(compact)
                            .map_err(|source| ReportParseError::Base64 { key, source })?
                    };
                    files.push(CaseFile::Embedded {
                        mime,
                        bytes: bytes.into(),
                    });
                }
            }
        }
    }
    Ok(files)
}

fn element_outcome(element: &serde_json::Value) -> ReportOutcome {
    let mut statuses = Vec::new();
    for key in ["before", "steps", "after"] {
        for item in element
            .get(key)
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            statuses.push(
                item.pointer("/result/status")
                    .and_then(|s| s.as_str())
                    .unwrap_or("undefined")
                    .to_string(),
            );
        }
    }
    if statuses.iter().any(|s| s == "failed") {
        ReportOutcome::Failed
    } else if statuses.is_empty() || statuses.iter().any(|s| s != "passed") {
        ReportOutcome::Skipped
    } else {
        ReportOutcome::Passed
    }
}

fn worse(a: ReportOutcome, b: ReportOutcome) -> ReportOutcome {
    let rank = |o| match o {
        ReportOutcome::Passed => 0,
        ReportOutcome::Skipped => 1,
        ReportOutcome::Failed => 2,
    };
    if rank(a) >= rank(b) { a } else { b }
}

/// Parse Swift Testing's JSON-lines event stream (`swift test
/// --experimental-event-stream-output`, module doc). A `test` record of
/// kind `function` declares a case, named by its `displayName`, else
/// its `name`; suites are not cases. A declared test with no event did
/// not run and is not a case. Its outcome comes from its `event`
/// records: an `issueRecorded` that is a failure (`isFailure`, or for a
/// stream without it an issue neither known nor a warning), or a
/// `testEnded` whose messages carry the `fail` symbol, fails it;
/// `testSkipped` skips it; `testStarted` then `testEnded` passes it;
/// started and never ended fails it. A suite's failing issue fails every
/// test inside it. A suite whose `testEnded` reports a failure that no
/// test or suite inside it recorded (setup or teardown failed) fails
/// every test inside it too; when a test inside did fail, the suite's
/// end only reports that, and its other tests keep their own outcome.
pub fn parse_swift_testing(text: &str) -> Result<Vec<ReportCase>, ReportParseError> {
    use std::collections::HashMap;

    #[derive(Default)]
    struct Seen {
        started: bool,
        ended: bool,
        skipped: bool,
        /// A failing issue recorded against it.
        failed: bool,
        /// Its `testEnded` reported a failure.
        ended_failed: bool,
    }
    let field = |value: &serde_json::Value, key: &str| {
        value.get(key).and_then(|v| v.as_str()).map(str::to_string)
    };
    let mut functions: Vec<(String, String, Option<String>)> = Vec::new();
    let mut suites: Vec<String> = Vec::new();
    let mut seen: HashMap<String, Seen> = HashMap::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let at = index + 1;
        let record: serde_json::Value = serde_json::from_str(line)
            .map_err(|source| ReportParseError::JsonLine { line: at, source })?;
        let payload = record
            .get("payload")
            .ok_or(ReportParseError::NoPayload { line: at })?;
        match record.get("kind").and_then(|v| v.as_str()) {
            Some("test") => {
                let id = field(payload, "id").ok_or(ReportParseError::NoTestId { line: at })?;
                if field(payload, "kind").as_deref() == Some("suite") {
                    suites.push(id);
                    continue;
                }
                let name = field(payload, "displayName")
                    .or_else(|| field(payload, "name"))
                    .filter(|n| !n.is_empty())
                    .ok_or_else(|| ReportParseError::NoTestName {
                        line: at,
                        id: id.clone(),
                    })?;
                let source_file = payload
                    .pointer("/sourceLocation/filePath")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                functions.push((id, name, source_file));
            }
            Some("event") => {
                let Some(test_id) = field(payload, "testID") else {
                    continue;
                };
                let entry = seen.entry(test_id).or_default();
                match field(payload, "kind").as_deref() {
                    Some("testStarted") => entry.started = true,
                    Some("testEnded") => {
                        entry.ended = true;
                        entry.ended_failed |= payload
                            .get("messages")
                            .and_then(|m| m.as_array())
                            .is_some_and(|messages| {
                                messages.iter().any(|m| {
                                    m.get("symbol").and_then(|s| s.as_str()) == Some("fail")
                                })
                            });
                    }
                    Some("testSkipped") => entry.skipped = true,
                    Some("issueRecorded") => {
                        entry.failed |= payload.get("issue").is_some_and(issue_is_failure);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if functions.is_empty() {
        return Err(ReportParseError::NoFunction);
    }
    let inside = |id: &str, suite: &str| {
        id.strip_prefix(suite)
            .is_some_and(|rest| rest.starts_with('/'))
    };
    let own_failure = |id: &str, function: bool| {
        seen.get(id)
            .is_some_and(|s| s.failed || (function && s.ended_failed))
    };
    let failed_suites: Vec<&String> = suites
        .iter()
        .filter(|suite| {
            let Some(state) = seen.get(*suite) else {
                return false;
            };
            let explained = || {
                functions
                    .iter()
                    .any(|(id, _, _)| inside(id, suite) && own_failure(id, true))
                    || suites
                        .iter()
                        .any(|other| inside(other, suite) && own_failure(other, false))
            };
            state.failed || (state.ended_failed && !explained())
        })
        .collect();
    let cases: Vec<ReportCase> = functions
        .iter()
        .filter_map(|(id, name, source_file)| {
            let seen = seen.get(id)?;
            let in_failed_suite = failed_suites.iter().any(|suite| inside(id, suite));
            let outcome = if seen.failed
                || seen.ended_failed
                || in_failed_suite
                || (seen.started && !seen.ended && !seen.skipped)
            {
                ReportOutcome::Failed
            } else if seen.skipped {
                ReportOutcome::Skipped
            } else if seen.started {
                ReportOutcome::Passed
            } else {
                return None;
            };
            Some(ReportCase {
                name: name.clone(),
                group: String::new(),
                tags: Vec::new(),
                outcome,
                attachments: Vec::new(),
                source_file: source_file.clone(),
            })
        })
        .collect();
    if cases.is_empty() {
        return Err(ReportParseError::NothingRan);
    }
    Ok(cases)
}

/// Whether a Swift Testing `issue` fails its test: its `isFailure` when
/// the stream carries it, else an issue that is neither a known issue nor
/// a warning.
fn issue_is_failure(issue: &serde_json::Value) -> bool {
    if let Some(failure) = issue.get("isFailure").and_then(serde_json::Value::as_bool) {
        return failure;
    }
    let known = issue
        .get("isKnown")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let warning = issue.get("severity").and_then(|v| v.as_str()) == Some("warning");
    !known && !warning
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence_attach::case_match::match_cases;
    use crate::evidence_attach::tests::JUNIT;
    use crate::evidence_attach::tests::names;

    #[test]
    fn report_parse_failures_are_errors() {
        parse_junit("<testsuites/>").unwrap_err();
        parse_junit("<testsuite><testcase name=\"a\">").unwrap_err();
        parse_junit("<testsuite><testcase/></testsuite>").unwrap_err();
        parse_cucumber("{}").unwrap_err();
        parse_cucumber("[]").unwrap_err();
        parse_cucumber("nope").unwrap_err();
        let bad_base64 = r#"[{"elements":[{"steps":[{"embeddings":[{"data":"!!!","mime_type":"text/plain"}]}]}]}]"#;
        parse_cucumber(bad_base64).unwrap_err();
        parse_swift_testing("{").unwrap_err();
        parse_swift_testing(r#"{"kind":"test"}"#).unwrap_err();
        parse_swift_testing(r#"{"kind":"test","payload":{}}"#).unwrap_err();
        parse_swift_testing(r#"{"kind":"test","payload":{"id":"t"}}"#).unwrap_err();
        parse_swift_testing("").unwrap_err();
        parse_swift_testing(r#"{"kind":"test","payload":{"id":"t","displayName":"n"}}"#)
            .unwrap_err();
    }

    #[test]
    fn junit_outcomes_and_escaped_names_parse() {
        let cases = parse_junit(JUNIT).unwrap();
        let outcomes: Vec<(&str, ReportOutcome)> =
            cases.iter().map(|c| (c.name.as_str(), c.outcome)).collect();
        assert_eq!(
            outcomes,
            vec![
                (
                    "spec_coverage::tests::cart_add_04_refuses_out_of_stock",
                    ReportOutcome::Passed
                ),
                ("cart.add.01 adds & counts", ReportOutcome::Passed),
                ("cart.add.010 later", ReportOutcome::Failed),
                ("cart.add.02 flaky", ReportOutcome::Skipped),
                ("cart.add.03 broken", ReportOutcome::Failed),
            ]
        );
        assert!(
            parse_junit("<testsuites/>").is_err(),
            "a report with no case binds nothing"
        );
        parse_junit("<testsuite><testcase name=\"x\">").unwrap_err();
    }

    /// evidence.add.139 (#411): only the suites' own attribute goes, and every other byte stays, behind a byte order mark too.
    #[test]
    fn evidence_add_139_a_report_loses_the_hostname_of_its_suites_and_nothing_else() {
        let report = "\u{feff}<?xml version=\"1.0\"?>\n<testsuites hostname='box' name=\"a hostname='x'\">\n  <testsuite name=\"s\"\n     hostname = \"runner-7\" tests=\"1\">\n    <testcase hostname=\"kept\" name=\"the hostname=&quot;y&quot; case\"><system-out>hostname=\"z\"</system-out></testcase>\n  </testsuite>\n  <testsuite hostname=\"empty\"/>\n  <!-- <testsuite hostname=\"c\"> --><testsuite><properties><property name=\"hostname\" value=\"p\"/></properties><system-err><![CDATA[<testsuite hostname=\"d\">]]></system-err></testsuite>\n</testsuites>\n";
        let kept = "\u{feff}<?xml version=\"1.0\"?>\n<testsuites name=\"a hostname='x'\">\n  <testsuite name=\"s\" tests=\"1\">\n    <testcase hostname=\"kept\" name=\"the hostname=&quot;y&quot; case\"><system-out>hostname=\"z\"</system-out></testcase>\n  </testsuite>\n  <testsuite/>\n  <!-- <testsuite hostname=\"c\"> --><testsuite><properties><property name=\"hostname\" value=\"p\"/></properties><system-err><![CDATA[<testsuite hostname=\"d\">]]></system-err></testsuite>\n</testsuites>\n";
        assert_eq!(without_hostname(report), kept);
        assert!(matches!(without_hostname(kept), Cow::Borrowed(_)));
    }

    /// The event stream a real `swift test --experimental-event-stream-output`
    /// run wrote (Swift 6.4, `tests/fixtures/swift-testing`).
    const SWIFT_EVENTS: &str = include_str!("../../tests/fixtures/swift-testing/events.jsonl");

    /// evidence.add.85: display name first, then the function name; a
    /// failing issue fails, `testSkipped` skips, started-and-ended passes,
    /// a parameterized test is one case; suites are not cases.
    #[test]
    fn evidence_add_85_swift_testing_stream_parses_names_and_outcomes() {
        let mut cases: Vec<(String, ReportOutcome)> = parse_swift_testing(SWIFT_EVENTS)
            .unwrap()
            .into_iter()
            .map(|c| (c.name, c.outcome))
            .collect();
        cases.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            cases,
            vec![
                (
                    "shop.cart.01 adding an item counts it".to_string(),
                    ReportOutcome::Passed
                ),
                (
                    "shop.cart.02 an empty cart counts zero".to_string(),
                    ReportOutcome::Passed
                ),
                (
                    "shop.cart.03 adding twice keeps both".to_string(),
                    ReportOutcome::Passed
                ),
                (
                    "shop.cart.05 a deliberately failing expectation".to_string(),
                    ReportOutcome::Failed
                ),
                (
                    "shop.cart.06 not run yet".to_string(),
                    ReportOutcome::Skipped
                ),
                (
                    "shop_cart_04_count_never_negative()".to_string(),
                    ReportOutcome::Passed
                ),
            ]
        );
        let parsed = parse_swift_testing(SWIFT_EVENTS).unwrap();
        assert_eq!(
            names(&match_cases(&parsed, &[], Some("shop.cart.04")).unwrap())[0].0,
            "shop_cart_04_count_never_negative()",
            "the function name carries the id"
        );

        let test = |id: &str| {
            format!(
                r#"{{"kind":"test","payload":{{"id":"M.S/{id}()","kind":"function","name":"{id}()"}},"version":0}}"#
            )
        };
        let event = |id: &str, kind: &str, extra: &str| {
            format!(
                r#"{{"kind":"event","payload":{{"kind":"{kind}","testID":"M.S/{id}()"{extra}}},"version":0}}"#
            )
        };
        let stream = [
            r#"{"kind":"test","payload":{"id":"M.S","kind":"suite","name":"S"},"version":0}"#
                .to_string(),
            test("a_b_01"),
            test("a_b_02"),
            test("a_b_03"),
            test("a_b_04"),
            event("a_b_01", "testStarted", ""),
            event("a_b_01", "issueRecorded", r#","issue":{"isKnown":true}"#),
            event("a_b_01", "testEnded", ""),
            event("a_b_02", "testStarted", ""),
            event("a_b_02", "issueRecorded", r#","issue":{"isKnown":false}"#),
            event("a_b_02", "testEnded", ""),
            event("a_b_03", "testStarted", ""),
        ]
        .join("\n");
        let outcomes: Vec<(String, ReportOutcome)> = parse_swift_testing(&stream)
            .unwrap()
            .into_iter()
            .map(|c| (c.name, c.outcome))
            .collect();
        assert_eq!(
            outcomes,
            vec![
                ("a_b_01()".to_string(), ReportOutcome::Passed),
                ("a_b_02()".to_string(), ReportOutcome::Failed),
                ("a_b_03()".to_string(), ReportOutcome::Failed),
            ],
            "a known issue passes (a stream without isFailure), an unknown one fails, a test that never ended fails, a test that never ran is no case"
        );
        let suite_issue = format!(
            "{stream}\n{}",
            r#"{"kind":"event","payload":{"kind":"issueRecorded","testID":"M.S","issue":{"isFailure":true}},"version":0}"#
        );
        assert!(
            parse_swift_testing(&suite_issue)
                .unwrap()
                .iter()
                .all(|c| c.outcome == ReportOutcome::Failed),
            "a suite's failing issue fails every test in it"
        );
        let suite_end_fail = r#"{"kind":"event","payload":{"kind":"testEnded","testID":"M.S","messages":[{"symbol":"fail","text":"Suite \"S\" failed after 0.001 seconds with 1 issue."}]},"version":0}"#;
        let unexplained = [
            r#"{"kind":"test","payload":{"id":"M.S","kind":"suite","name":"S"},"version":0}"#
                .to_string(),
            test("a_b_01"),
            event("a_b_01", "testStarted", ""),
            event("a_b_01", "testEnded", ""),
            suite_end_fail.to_string(),
        ]
        .join("\n");
        assert_eq!(
            parse_swift_testing(&unexplained).unwrap()[0].outcome,
            ReportOutcome::Failed,
            "a suite whose end reports a failure no test inside it recorded fails its tests, with no issueRecorded for them"
        );
        let explained = format!("{stream}\n{suite_end_fail}");
        assert_eq!(
            parse_swift_testing(&explained).unwrap()[0],
            ReportCase {
                name: "a_b_01()".to_string(),
                group: String::new(),
                tags: Vec::new(),
                outcome: ReportOutcome::Passed,
                attachments: Vec::new(),
                source_file: None
            },
            "a suite's end that reports a failing test inside it leaves that test's siblings as they ended"
        );
        let ended_failed = [
            test("a_b_01"),
            event("a_b_01", "testStarted", ""),
            event(
                "a_b_01",
                "testEnded",
                r#","messages":[{"symbol":"fail","text":"failed"}]"#,
            ),
        ]
        .join("\n");
        assert_eq!(
            parse_swift_testing(&ended_failed).unwrap()[0].outcome,
            ReportOutcome::Failed,
            "a test whose own end reports a failure failed"
        );

        parse_swift_testing("<testsuite/>").unwrap_err();
        parse_swift_testing(&test("a_b_01")).unwrap_err();
        parse_swift_testing("").unwrap_err();
    }

    /// A testcase's attachments are the `[[ATTACHMENT|..]]` lines of ITS
    /// system-out (text, CDATA, entities), not another case's nor a
    /// suite-level one.
    #[test]
    fn junit_attachments_belong_to_their_case() {
        let cases = parse_junit(
            "<testsuite><system-out>[[ATTACHMENT|suite.png]]</system-out>\
             <testcase name=\"a.b.01\"><system-out><![CDATA[\n[[ATTACHMENT|x/1.png]]\n\n  [[ATTACHMENT|x/2.png]]\nnot one\n]]></system-out></testcase>\
             <testcase name=\"a.b.02\"><system-out>[[ATTACHMENT|a&amp;b.png]]</system-out></testcase>\
             <testcase name=\"a.b.03\"/></testsuite>",
        )
        .unwrap();
        let paths = |case: &ReportCase| -> Vec<String> {
            case.attachments
                .iter()
                .map(|f| match f {
                    CaseFile::Path(p) => p.clone(),
                    CaseFile::Embedded { .. } => unreachable!(),
                })
                .collect()
        };
        assert_eq!(paths(&cases[0]), ["x/1.png", "x/2.png"]);
        assert_eq!(paths(&cases[1]), ["a&b.png"]);
        assert!(cases[2].attachments.is_empty());
    }

    /// A report the way a JUnit writer with a namespace prefix emits it: entities and character references in attribute values and in
    /// `<system-out>` text, CDATA that stays literal, a literal line break in an attribute, and `[[ATTACHMENT|..]]` text outside a
    /// case's own `<system-out>`. The names, groups, outcomes and attachments come out decoded exactly once.
    #[test]
    fn evidence_release053_10_junit_entities_cdata_attributes_and_namespaces_decode_once() {
        let report = r#"<?xml version="1.0" encoding="UTF-8"?>
<j:testsuites xmlns:j="urn:junit:report">
  <j:testsuite name="cart &amp; checkout" tests="6" failures="2" skipped="1">
    <j:system-out>[[ATTACHMENT|suite-level.png]]</j:system-out>
    <j:testcase classname="cart &gt; totals" name="cart.add.01 adds &quot;a&quot; &amp; &apos;b&apos; &#x41;&#66;" time="0.012"/>
    <j:testcase classname="cart" name="cart.add.02 two&#10;lines, one
literal break">
      <j:system-out>stock &lt;low&gt; &amp; &#35;ok
[[ATTACHMENT|shots/a&amp;b.png]]
[[ATTACHMENT|shots/x&amp;lt;y.png]]
<![CDATA[
[[ATTACHMENT|shots/<raw>&amp;.png]]
not an attachment: &amp;
]]>&#10;[[ATTACHMENT|shots/c&#x2f;d.png]]</j:system-out>
    </j:testcase>
    <j:testcase classname="cart" name="cart.add.03 fails &lt;1&gt;">
      <j:failure message="expected &lt;1&gt; but was &lt;2&gt;" type="AssertionError"><![CDATA[
at cart.rs:10 <1> != <2> && more
[[ATTACHMENT|inside-failure.png]]
]]></j:failure>
    </j:testcase>
    <j:testcase classname="cart" name="cart.add.04 skipped"><j:skipped message="not on &amp;ios"/></j:testcase>
    <j:testcase name="cart.add.05 error &amp; skip"><j:skipped/><j:error message="x &#38; y"/></j:testcase>
    <j:testcase classname="cart" name="a &amp;lt;b&amp;gt;"/>
  </j:testsuite>
</j:testsuites>"#;
        let cases = parse_junit(report).unwrap();

        let rows: Vec<(&str, &str, ReportOutcome)> = cases
            .iter()
            .map(|c| (c.name.as_str(), c.group.as_str(), c.outcome))
            .collect();
        assert_eq!(
            rows,
            vec![
                (
                    "cart.add.01 adds \"a\" & 'b' AB",
                    "cart > totals",
                    ReportOutcome::Passed
                ),
                (
                    "cart.add.02 two\nlines, one literal break",
                    "cart",
                    ReportOutcome::Passed
                ),
                ("cart.add.03 fails <1>", "cart", ReportOutcome::Failed),
                ("cart.add.04 skipped", "cart", ReportOutcome::Skipped),
                ("cart.add.05 error & skip", "", ReportOutcome::Failed),
                ("a &lt;b&gt;", "cart", ReportOutcome::Passed),
            ]
        );
        let count = |outcome: ReportOutcome| cases.iter().filter(|c| c.outcome == outcome).count();
        assert_eq!(
            (
                count(ReportOutcome::Passed),
                count(ReportOutcome::Failed),
                count(ReportOutcome::Skipped)
            ),
            (3, 2, 1)
        );

        let paths = |case: &ReportCase| -> Vec<String> {
            case.attachments
                .iter()
                .map(|f| match f {
                    CaseFile::Path(p) => p.clone(),
                    CaseFile::Embedded { .. } => unreachable!(),
                })
                .collect()
        };
        assert_eq!(
            paths(&cases[1]),
            [
                "shots/a&b.png",
                "shots/x&lt;y.png",
                "shots/<raw>&amp;.png",
                "shots/c/d.png"
            ],
            "text and references decode, CDATA stays literal, and `&amp;lt;` is decoded once, to `&lt;`"
        );
        for (i, case) in cases.iter().enumerate().filter(|(i, _)| *i != 1) {
            assert!(
                case.attachments.is_empty(),
                "case {i} owns no attachment: the suite's and a failure body's lines are not its own"
            );
        }
    }
}
