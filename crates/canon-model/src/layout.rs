//! The one rule every store names a record by (0.30 `ledger-naming`,
//! `docs/design/010-ledger-layout.md` R1–R10).
//!
//! ```text
//! kind=<kind>/<component>_<component>…_<digest8>.json
//! ```
//!
//! In a git tier a review and a finding lie one folder deeper ([`folder`]), and the evidence of one command is one file of many
//! records (`canon_store::evidence_files`).
//!
//! This module is the component table of the design: [`components`] gives
//! each kind's name components as TYPED values ([`Component`]), read from
//! the record's own body. Folds, query output, cursors and error messages
//! use the typed components ([`display_key`]); only [`Name`] escapes and
//! joins them, so the git ledger, the archive, `_staging`, a plugin
//! overlay and the sqlite `(kind, id, digest)` keys are the same string.
//!
//! # Escaping (R6)
//! A component is written in its canonical lowercase form. Every byte
//! outside `[a-z0-9.-]` (an uppercase letter, `_`, `/`, `#` …) becomes `+`
//! and two lowercase hex digits: reversible ([`unescape`]), safe on
//! case-insensitive file systems. Typed ids of the kebab/dot grammars never need it; a free-text
//! id (work id, regime key) and a task id's `#` do. A name whose stem
//! (key and digest) is over [`MAX_STEM_BYTES`] bytes replaces its
//! free-text components with `h` and the first 16 hex digits of the
//! SHA-256 of the value (the value stays in the body).

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::envelope::RecordKind;
use crate::evidence::{EvidenceViolation, FailureClass};
use crate::ids::RunId;

/// A stem (components and digest, no extension) longer than this has its
/// free-text components replaced by `h<16 hex>`.
pub const MAX_STEM_BYTES: usize = 200;

/// The folders and the name of a record's path as a message shows it. A machine shows it with its own separator, and no name of
/// a record has either of the two in it (R6), so a comparison of the parts holds on every machine and one of the text does not.
pub fn shown_parts(path: &str) -> impl DoubleEndedIterator<Item = &str> {
    path.split(['/', '\\'])
}

/// The kind whose folder the shown path of a record starts with.
pub fn shown_kind(path: &str) -> Option<&str> {
    shown_parts(path).next()?.strip_prefix("kind=")
}

/// The hex digits of a content digest in a name (R7).
pub const DIGEST_LEN: usize = 8;

/// One component of a record's name, before escaping.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Component {
    /// The field an alternative key holds (`scenario`, `change`, `task`, `run`).
    Tag(&'static str),
    /// A typed id, in its canonical lowercase form.
    Id(String),
    /// A free-text id: shortened to a hash when the name is too long.
    Text(String),
    /// An integer, written plain decimal.
    Int(i64),
}

impl Component {
    /// The component's value as the user knows it (never escaped).
    pub fn value(&self) -> String {
        match self {
            Component::Tag(tag) => (*tag).to_string(),
            Component::Id(text) | Component::Text(text) => text.clone(),
            Component::Int(n) => n.to_string(),
        }
    }

    fn escaped(&self) -> String {
        match self {
            Component::Int(n) => n.to_string(),
            Component::Tag(tag) => (*tag).to_string(),
            Component::Id(text) | Component::Text(text) => escape(text),
        }
    }
}

/// Escape one component (R6): every byte outside `[a-z0-9.-]` as `+` and
/// two lowercase hex digits.
pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.' || byte == b'-' {
            out.push(char::from(byte));
        } else {
            out.push('+');
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}

/// The inverse of [`escape`]; `None` when `escaped` is not one.
pub fn unescape(escaped: &str) -> Option<String> {
    let bytes = escaped.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            let hex = escaped.get(i + 1..i + 3)?;
            if !hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return None;
            }
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The components as the user reads them, joined by `_`: the form query's
/// ID column, cursors and error messages use. Not an identity (a free-text
/// value may itself hold `_`); use [`Name::key`] to name a file or row.
pub fn display_key(components: &[Component]) -> String {
    components
        .iter()
        .map(Component::value)
        .collect::<Vec<_>>()
        .join("_")
}

/// A record's name in every store: the escaped, joined key and the digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    /// The escaped components joined by `_` (the sqlite/Postgres `id`).
    pub key: String,
    /// The content digest (8 hex digits).
    pub digest: String,
}

impl Name {
    /// `<key>_<digest>`.
    pub fn stem(&self) -> String {
        format!("{}_{}", self.key, self.digest)
    }

    /// `kind=<kind>/<stem>.<extension>`, relative to a tier root.
    pub fn relative_path(&self, kind_dir: &str, extension: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(format!("kind={kind_dir}"))
            .join(format!("{}.{extension}", self.stem()))
    }
}

/// Build the name of `components` with `digest` (R1–R7).
pub fn name(components: &[Component], digest: &str) -> Name {
    let join = |shorten: bool| -> String {
        components
            .iter()
            .map(|component| match component {
                Component::Text(text) if shorten => shortened(text),
                other => other.escaped(),
            })
            .collect::<Vec<_>>()
            .join("_")
    };
    let mut key = join(false);
    if key.len() + 1 + digest.len() > MAX_STEM_BYTES
        && components.iter().any(|c| matches!(c, Component::Text(_)))
    {
        key = join(true);
    }
    Name {
        key,
        digest: digest.to_string(),
    }
}

/// `h` and the first 16 hex digits of the value's SHA-256: what replaces a
/// free-text component in a name over [`MAX_STEM_BYTES`].
pub fn shortened(value: &str) -> String {
    format!("h{}", &sha256_hex(value)[..16])
}

fn sha256_hex(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Split a record file stem (`<key>_<digest>`) into its key and digest
/// text. For a reader that has only a file name (archive scoping); a
/// record's own digest is always computed from its body (R10).
pub fn split_stem(stem: &str) -> Option<(&str, &str)> {
    let (key, digest) = stem.rsplit_once('_')?;
    (digest.len() == DIGEST_LEN
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && !key.is_empty())
    .then_some((key, digest))
}

/// Split a name key after its first component: no escaped component holds a `_` (R6), so the first `_` ends it.
pub fn split_key(key: &str) -> Option<(&str, &str)> {
    key.split_once('_')
}

fn malformed(subject: &str, detail: impl Into<String>) -> EvidenceViolation {
    EvidenceViolation::new(FailureClass::Malformed, subject, detail)
}

fn text<'a>(json: &'a Value, field: &str) -> Result<&'a str, EvidenceViolation> {
    json.get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| malformed(field, format!("missing or non-string `{field}` field")))
}

fn int(json: &Value, field: &str) -> Result<i64, EvidenceViolation> {
    json.get(field)
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed(field, format!("missing or non-integer `{field}` field")))
}

fn id(json: &Value, field: &str) -> Result<Component, EvidenceViolation> {
    Ok(Component::Id(text(json, field)?.to_string()))
}

/// A `RunId` is a case-insensitive ULID: written in its canonical
/// lowercase form (26 characters).
fn run_id(json: &Value, field: &str) -> Result<Component, EvidenceViolation> {
    let raw = text(json, field)?;
    let canonical = RunId::parse(raw).map_or_else(|_| raw.to_string(), |run| run.to_string());
    Ok(Component::Id(canonical.to_ascii_lowercase()))
}

fn present_string(json: &Value, field: &str) -> Option<String> {
    json.get(field).and_then(Value::as_str).map(str::to_string)
}

/// Whether an evidence body carries at least one join key.
pub fn evidence_has_a_key(json: &Value) -> bool {
    ["task_id", "scenario_id", "run_id"]
        .into_iter()
        .any(|field| {
            json.get(field)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
        })
}

/// The error of an evidence record with no `task_id`, `scenario_id` or
/// `run_id` (F5): the model refuses it, so no store can hold one.
pub fn keyless_evidence() -> EvidenceViolation {
    malformed(
        "evidence",
        "an evidence record needs a `task_id`, a `scenario_id` or a `run_id`; none was given, so it names nothing and no store accepts it",
    )
}

/// This kind's name components, read from the record's own body (the
/// component table, design R2/R3). The ONLY input is the body: never the
/// directory a file was found in.
pub fn components(kind: RecordKind, json: &Value) -> Result<Vec<Component>, EvidenceViolation> {
    Ok(match kind {
        RecordKind::Change => vec![id(json, "change_id")?],
        RecordKind::Task => vec![id(json, "task_id")?],
        RecordKind::Scenario => vec![id(json, "project_id")?, id(json, "scenario_id")?],
        RecordKind::Run => vec![run_id(json, "run_id")?],
        RecordKind::WorkEvent => vec![
            Component::Text(text(json, "work_id")?.to_string()),
            Component::Id(text(json, "event_id")?.to_ascii_lowercase()),
        ],
        RecordKind::Review => {
            let project = id(json, "project_id")?;
            // A surface review (0.77) names its surface; a change-level review (0.23) names its change instead of a scenario.
            if let Some(surface) = json
                .get("surface")
                .and_then(|s| s.get("surface"))
                .and_then(Value::as_str)
            {
                vec![
                    project,
                    Component::Tag("surface"),
                    Component::Id(surface.to_string()),
                ]
            } else if json.get("scenario_id").is_none() {
                vec![project, Component::Tag("change"), id(json, "change_id")?]
            } else {
                vec![
                    project,
                    Component::Tag("scenario"),
                    id(json, "scenario_id")?,
                ]
            }
        }
        RecordKind::Divergence => {
            vec![
                id(json, "project_id")?,
                id(json, "scenario_id")?,
                Component::Int(int(json, "run_seq")?),
                Component::Int(int(json, "round")?),
            ]
        }
        RecordKind::Trajectory => vec![run_id(json, "run_id")?],
        RecordKind::StrategyItem => vec![Component::Text(text(json, "regime_key")?.to_string())],
        RecordKind::Evidence => {
            let project = Component::Id(
                present_string(json, "project_id").unwrap_or_else(|| "-".to_string()),
            );
            let (tag, field) = if json.get("task_id").and_then(Value::as_str).is_some() {
                ("task", "task_id")
            } else if json.get("scenario_id").and_then(Value::as_str).is_some() {
                ("scenario", "scenario_id")
            } else if json.get("run_id").and_then(Value::as_str).is_some() {
                ("run", "run_id")
            } else {
                return Err(keyless_evidence());
            };
            let key = if tag == "run" {
                run_id(json, field)?
            } else {
                id(json, field)?
            };
            vec![project, Component::Tag(tag), key]
        }
        RecordKind::Subject => vec![id(json, "subject_id")?],
        RecordKind::Finding => vec![
            id(json, "change_id")?,
            Component::Int(int(json, "round")?),
            Component::Int(int(json, "seq")?),
        ],
        RecordKind::ChangeState => vec![id(json, "change_id")?],
        RecordKind::WorkflowEvent => {
            vec![id(json, "change_id")?, Component::Int(int(json, "seq")?)]
        }
        RecordKind::PreservationEvent => {
            vec![Component::Id(
                text(json, "operation_id")?.to_ascii_lowercase(),
            )]
        }
        RecordKind::ScenarioState => {
            vec![id(json, "project_id")?, id(json, "scenario_id")?]
        }
        RecordKind::FindingSettlement => vec![
            id(json, "change_id")?,
            Component::Int(int(json, "round")?),
            Component::Int(int(json, "seq")?),
        ],
        RecordKind::ItemEvent => {
            // a line about a whole source names no item
            let (source, item) = match json.get("item") {
                Some(_) => {
                    let item = text(json, "item")?;
                    item.split_once('#')
                        .ok_or_else(|| malformed("item", "`item` is not `<source>#<item>`"))?
                }
                None => (text(json, "source")?, "-"),
            };
            vec![
                Component::Text(source.to_string()),
                Component::Text(item.to_string()),
                Component::Id(text(json, "event_id")?.to_ascii_lowercase()),
            ]
        }
        RecordKind::DirectiveEvent => vec![
            Component::Text(text(json, "directive")?.to_string()),
            // what the line says, so that whoever lists the names knows which repositories have a `settled` line
            id(json, "event")?,
            Component::Id(text(json, "event_id")?.to_ascii_lowercase()),
        ],
        RecordKind::CiRun => {
            let ci = json
                .get("ci")
                .ok_or_else(|| malformed("ci", "`ci` object is missing"))?;
            vec![
                Component::Text(text(ci, "provider")?.to_string()),
                Component::Text(text(ci, "run")?.to_string()),
                Component::Int(int(ci, "attempt")?),
            ]
        }
        RecordKind::MilestoneEvent => vec![
            Component::Text(text(json, "milestone_id")?.to_string()),
            id(json, "event")?,
            Component::Id(text(json, "event_id")?.to_ascii_lowercase()),
        ],
    })
}

/// The folder below `kind=<kind>/` a git tier keeps this record in: a review's area, a finding's change and an event's work, so
/// that no folder holds more files than a code host lists. `None` for every other kind. A review that names a change has no area (`area=-`).
pub fn folder(kind: RecordKind, json: &Value) -> Result<Option<String>, EvidenceViolation> {
    Ok(match kind {
        RecordKind::Review => {
            let area = if json.get("scenario_id").is_some() {
                let scenario = text(json, "scenario_id")?;
                escape(scenario.split_once('.').map_or(scenario, |(area, _)| area))
            } else {
                "-".to_string()
            };
            Some(format!("area={area}"))
        }
        RecordKind::Finding => Some(format!("change={}", escape(text(json, "change_id")?))),
        RecordKind::WorkEvent => Some(work_folder(text(json, "work_id")?)),
        _ => None,
    })
}

/// The folder of the events of one work. An id whose escaped form would make too long a name is written as [`shortened`].
pub fn work_folder(work_id: &str) -> String {
    let mut escaped = escape(work_id);
    // Windows drops a dot at the end of a folder's name
    if escaped.ends_with('.') {
        escaped.pop();
        escaped.push_str("+2e");
    }
    if escaped.len() > MAX_STEM_BYTES {
        format!("work={}", shortened(work_id))
    } else {
        format!("work={escaped}")
    }
}

/// The name template of `kind`, for `canon context` and error messages.
pub fn template(kind: RecordKind) -> String {
    let parts = match kind {
        RecordKind::Change => "{change_id}",
        RecordKind::Task => "{task_id}",
        RecordKind::Scenario => "{project_id}_{scenario_id}",
        RecordKind::Run | RecordKind::Trajectory => "{run_id}",
        RecordKind::WorkEvent => "work={work_id}/{work_id}_{event_id}",
        RecordKind::Review => {
            "area={area|-}/{project_id}_(scenario_{scenario_id}|change_{change_id})"
        }
        RecordKind::Divergence => "{project_id}_{scenario_id}_{run_seq}_{round}",
        RecordKind::StrategyItem => "{regime_key}",
        RecordKind::Evidence => {
            return "kind=evidence/month={yyyy-mm}/{time}_{digest8}.jsonl".to_string();
        }
        RecordKind::Subject => "{subject_id}",
        RecordKind::Finding => "change={change_id}/{change_id}_{round}_{seq}",
        RecordKind::ChangeState => "{change_id}",
        RecordKind::WorkflowEvent => "{change_id}_{seq}",
        RecordKind::PreservationEvent => "{operation_id}",
        RecordKind::ScenarioState => "{project_id}_{scenario_id}",
        RecordKind::FindingSettlement => "{change_id}_{round}_{seq}",
        RecordKind::ItemEvent => "{source}_{item|-}_{event_id}",
        RecordKind::DirectiveEvent => "{directive}_{event}_{event_id}",
        RecordKind::CiRun => "{provider}_{run}_{attempt}",
        RecordKind::MilestoneEvent => "{milestone_id}_{event}_{event_id}",
    };
    format!("kind={}/{parts}_{{digest8}}.json", kind.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn escape_keeps_the_safe_set_and_reverses() {
        assert_eq!(escape("abc-1.2"), "abc-1.2");
        assert_eq!(escape("Ab_c/d#1"), "+41b+5fc+2fd+231");
        for value in ["Ab_c/d#1", "plain", "한글 id", "a+b"] {
            assert_eq!(unescape(&escape(value)).as_deref(), Some(value));
        }
        assert_eq!(unescape("+zz"), None);
    }

    #[test]
    fn evidence_names_tag_the_key_and_lead_with_the_project() {
        let body = json!({"project_id": "canon", "scenario_id": "vocab.typed.01", "run_id": "01HZ0000000000000000000000"});
        let c = components(RecordKind::Evidence, &body).unwrap();
        assert_eq!(
            name(&c, "abcd1234").stem(),
            "canon_scenario_vocab.typed.01_abcd1234"
        );
        let keyed_by_task = json!({"task_id": "x#1.2", "scenario_id": "vocab.typed.01"});
        assert_eq!(
            name(
                &components(RecordKind::Evidence, &keyed_by_task).unwrap(),
                "abcd1234"
            )
            .stem(),
            "-_task_x+231.2_abcd1234"
        );
    }

    #[test]
    fn keyless_evidence_has_no_name() {
        let err = components(RecordKind::Evidence, &json!({"project_id": "canon"})).unwrap_err();
        assert_eq!(err.subject, "evidence");
    }

    #[test]
    fn run_ids_are_written_lowercase() {
        let body = json!({"run_id": "01HZ0000000000000000000000"});
        let c = components(RecordKind::Run, &body).unwrap();
        assert_eq!(
            name(&c, "00000000").stem(),
            "01hz0000000000000000000000_00000000"
        );
    }

    #[test]
    fn a_long_free_text_component_becomes_a_hash() {
        let long = "S".repeat(300);
        let c = components(RecordKind::StrategyItem, &json!({"regime_key": long})).unwrap();
        let n = name(&c, "00000000");
        assert_eq!(n.key.len(), 17);
        assert!(n.key.starts_with('h'));
        assert_eq!(
            name(
                &components(
                    RecordKind::StrategyItem,
                    &json!({"regime_key": "Short/one"})
                )
                .unwrap(),
                "00000000"
            )
            .key,
            "+53hort+2fone"
        );
    }

    #[test]
    fn the_events_of_a_work_share_a_folder_whatever_its_id_is() {
        let of = |work: &str| {
            let body = json!({"work_id": work, "event_id": "01M9ZZN98KG7C8RR2WP9J5VPK8"});
            let stem = name(
                &components(RecordKind::WorkEvent, &body).unwrap(),
                "0a1b2c3d",
            )
            .stem();
            (folder(RecordKind::WorkEvent, &body).unwrap().unwrap(), stem)
        };
        assert_eq!(
            of("chain_885b"),
            (
                "work=chain+5f885b".to_string(),
                "chain+5f885b_01m9zzn98kg7c8rr2wp9j5vpk8_0a1b2c3d".to_string()
            )
        );
        let (long, stem) = of(&"A".repeat(128));
        assert!(
            long.len() < 30 && stem.len() <= MAX_STEM_BYTES,
            "{long} {stem}"
        );
        assert_ne!(of("a").0, of("A").0);
        assert_eq!(of("a.").0, "work=a+2e", "Windows drops a dot at the end");
        assert_eq!(of("a.b").0, "work=a.b");
    }

    #[test]
    fn review_name_has_no_pin() {
        let body =
            json!({"project_id": "canon", "scenario_id": "gate.check.104", "pin": "a".repeat(40)});
        assert_eq!(
            name(&components(RecordKind::Review, &body).unwrap(), "e7f52dd1").stem(),
            "canon_scenario_gate.check.104_e7f52dd1"
        );
        let change = json!({"project_id": "canon", "change_id": "canon-0-28", "pin": "a"});
        assert_eq!(
            name(
                &components(RecordKind::Review, &change).unwrap(),
                "e7f52dd1"
            )
            .stem(),
            "canon_change_canon-0-28_e7f52dd1"
        );
    }

    #[test]
    fn integers_are_unpadded_and_order_numerically() {
        let body = json!({"change_id": "canon-0-28", "round": 2, "seq": 2});
        assert_eq!(
            name(&components(RecordKind::Finding, &body).unwrap(), "b10258db").stem(),
            "canon-0-28_2_2_b10258db"
        );
        assert!(Component::Int(9) < Component::Int(10));
    }

    #[test]
    fn split_stem_takes_the_last_eight_hex_digits() {
        assert_eq!(split_stem("a_b_0123abcd"), Some(("a_b", "0123abcd")));
        assert_eq!(split_stem("a_b_0123abcg"), None);
    }
}
