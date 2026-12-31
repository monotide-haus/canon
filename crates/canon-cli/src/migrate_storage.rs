//! `canon migrate`'s storage step (0.46 `storage-local-mode`, F1 and F2): the removed placement keys of `canon.yaml`
//! (`tiers`, `routing`, `aging`, `artifact_store`) are deleted and `storage:` is written where `tiers:` was, or at the end.
//! [`HANDOFF_TEMPLATES`], which nothing reads any more, is deleted the same way.
//!
//! The edit is textual: a key's block and the comment lines right above it go, the `storage:` block takes the place of
//! `tiers:`, and every other byte stays. The result is refused unless it parses to the old document without the removed keys
//! and with the `storage:` block, and reads clean as a storage setting.
//!
//! Before anything is deleted the entries are read at the value level, to see where they point:
//! - a `tiers` rung whose `root` or `path` is not the place canon keeps its files at, and a `routing` or `aging` entry that
//!   sends records to a local store other than their fixed place, are refused (the rows would stay where nothing reads them);
//! - a rung on Postgres or S3, and an entry that points at one, are dropped with the warning `STORAGE_ROWS_NOT_CARRIED`
//!   (once per key, the schema, the bucket or the entry as `field`): canon no longer reads those stores;
//! - entries of `trajectory` (and of the retired `session` and `event` kinds) are dropped without a word;
//! - an `artifact_store` that names anything but `local` is refused: the bytes the gate reads would not be local.

use std::collections::BTreeMap;

use canon_model::envelope::RecordKind;
use canon_store::storage::{OLD_KEYS, Placement, StorageConfig, StorageError, placement};
use canon_store::tier::UNREAD_KIND;
use serde_yaml::Value;

use crate::cli_error::CliError;

const FIXED_LEDGER: &str = canon_model::paths::LEDGER_DIR;
/// The sqlite path the removed `tiers.hot.path` setting defaulted to: the name the progress database had then.
const FIXED_HOT: &str = canon_model::paths::LEGACY_PROGRESS_DB;

/// The key that named the body templates of the record kind `handoff`.
const HANDOFF_TEMPLATES: &str = "handoff_templates";

/// What is wrong with a `canon.yaml` that still holds [`HANDOFF_TEMPLATES`]; `None` without it.
pub(crate) fn handoff_templates_in(text: &str) -> Option<String> {
    if !text.contains(HANDOFF_TEMPLATES) {
        return None;
    }
    let doc: Value = serde_yaml::from_str(text).ok()?;
    doc.get(HANDOFF_TEMPLATES)
        .map(|_| format!("canon.yaml holds `{HANDOFF_TEMPLATES}`, which canon no longer reads"))
}

/// Every top-level key the step deletes.
fn removed_keys() -> impl Iterator<Item = &'static str> {
    OLD_KEYS.into_iter().chain([HANDOFF_TEMPLATES])
}

/// Kinds whose entries are dropped without a warning: the learn store keeps trajectories in `.canon/learn`, and the other two
/// kinds are retired.
const DROPPED_KINDS: [&str; 3] = ["trajectory", "session", "event"];

/// A removed block: the old key and its 1-based, inclusive lines in the file that was read (comments above it included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub key: &'static str,
    pub first: usize,
    pub last: usize,
}

impl Removed {
    /// `line 3` or `lines 3-12`.
    pub fn lines(&self) -> String {
        if self.first == self.last {
            format!("line {}", self.first)
        } else {
            format!("lines {}-{}", self.first, self.last)
        }
    }
}

/// A setting whose rows or objects live in a store canon no longer reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCarried {
    /// The Postgres schema, the bucket, or the entry (`routing.evidence`).
    pub field: String,
    pub message: String,
}

/// What the step does to one `canon.yaml`.
#[derive(Debug, Clone)]
pub struct Step {
    /// The text after the step; the text that was read when there is nothing to do.
    pub text: String,
    pub removed: Vec<Removed>,
    /// Whether the step writes a `storage:` block.
    pub writes_storage: bool,
    pub not_carried: Vec<NotCarried>,
}

impl Step {
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && !self.writes_storage
    }

    /// Says each [`NotCarried`] as the warning `STORAGE_ROWS_NOT_CARRIED`.
    pub fn warn(&self) {
        for item in &self.not_carried {
            crate::json_out::warn_at(
                "STORAGE_ROWS_NOT_CARRIED",
                Some(&item.field),
                item.message.clone(),
            );
        }
    }
}

/// Why the step refuses; nothing is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The `storage:` setting or an entry of a removed key cannot be carried over; the message names the `canon.yaml` key.
    Storage { message: String },
    /// `canon.yaml` does not parse or cannot be edited safely.
    Edit(String),
}

impl Refusal {
    pub fn into_error(self) -> CliError {
        match self {
            Refusal::Storage { message } => crate::cli_error::refused("CONFIG_INVALID", message).reason("STORAGE").hint(atip::Hint::text("fix the key the message names in canon.yaml, then run `canon migrate` again; canon.yaml was not changed")),
            Refusal::Edit(message) => crate::cli_error::refused("CONFIG_INVALID", message).reason("CANON_YAML").hint(atip::Hint::text("fix what the message names, then run `canon migrate` again; canon.yaml was not changed")),
        }
    }
}

fn from_storage_error(error: StorageError) -> Refusal {
    match error.field() {
        Some(_) => Refusal::Storage {
            message: error.to_string(),
        },
        None => Refusal::Edit(error.to_string()),
    }
}

fn normalized(path: &str) -> &str {
    path.trim_start_matches("./").trim_end_matches('/')
}

/// Where a rung of the removed `tiers:` kept its records.
#[derive(Debug, PartialEq, Eq)]
enum Backend {
    Git,
    Sqlite,
    Remote,
    Other,
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn refuse(why: String) -> Refusal {
    Refusal::Storage { message: why }
}

/// The step for `text`, the `canon.yaml` that was read.
pub fn plan(text: &str) -> Result<Step, Refusal> {
    let doc: Value = serde_yaml::from_str(text)
        .map_err(|e| Refusal::Edit(format!("canon.yaml is not valid YAML: {e}")))?;
    let present: Vec<&'static str> = doc.as_mapping().map_or_default(|map| {
        removed_keys()
            .filter(|key| map.contains_key(*key))
            .collect()
    });
    if present.is_empty() {
        StorageConfig::from_yaml(text).map_err(from_storage_error)?;
        return Ok(Step {
            text: text.to_string(),
            removed: Vec::new(),
            writes_storage: false,
            not_carried: Vec::new(),
        });
    }
    let not_carried = read_entries(&doc)?;
    let writes_storage =
        doc.get("storage").is_none() && present.iter().any(|key| *key != HANDOFF_TEMPLATES);
    let (out, removed) = edit(text, &doc, writes_storage)?;
    Ok(Step {
        text: out,
        removed,
        writes_storage,
        not_carried,
    })
}

/// Reads the entries of the removed keys: the warnings, or the first entry that cannot be carried over.
fn read_entries(doc: &Value) -> Result<Vec<NotCarried>, Refusal> {
    let mut warnings: Vec<NotCarried> = Vec::new();
    let mut warn = |field: String, message: String| {
        if !warnings.iter().any(|have| have.field == field) {
            warnings.push(NotCarried { field, message });
        }
    };
    let mut backends: BTreeMap<String, Backend> = BTreeMap::new();
    for (rung, config) in doc
        .get("tiers")
        .and_then(Value::as_mapping)
        .into_iter()
        .flatten()
    {
        let Some(rung) = rung.as_str() else { continue };
        let kind = match text_of(config, "backend") {
            Some("git") => {
                if let Some(root) =
                    text_of(config, "root").filter(|root| normalized(root) != FIXED_LEDGER)
                {
                    return Err(refuse(format!(
                        "canon.yaml `tiers.{rung}.root` is `{root}`: canon keeps the ledger at `{FIXED_LEDGER}`; move the directory there, delete the key, then run `canon migrate` again"
                    )));
                }
                Backend::Git
            }
            Some("sqlite") => {
                if let Some(path) =
                    text_of(config, "path").filter(|path| normalized(path) != FIXED_HOT)
                {
                    return Err(refuse(format!(
                        "canon.yaml `tiers.{rung}.path` is `{path}`: canon keeps the sqlite file at `{FIXED_HOT}`; move it there, delete the key, then run `canon migrate` again"
                    )));
                }
                Backend::Sqlite
            }
            Some("postgres") => {
                let schema = text_of(config, "schema").unwrap_or(rung);
                warn(
                    schema.to_string(),
                    format!(
                        "`tiers.{rung}` is the Postgres schema `{schema}`: canon no longer reads it, its rows are not copied, and `{}` starts empty",
                        canon_model::paths::PROGRESS_DB_FILE
                    ),
                );
                Backend::Remote
            }
            Some("s3") => {
                let bucket = text_of(config, "bucket")
                    .or_else(|| text_of(config, "bucket_env"))
                    .unwrap_or(rung);
                warn(
                    bucket.to_string(),
                    format!(
                        "`tiers.{rung}` is the S3 bucket `{bucket}`: canon no longer reads it, its objects are not copied"
                    ),
                );
                Backend::Remote
            }
            _ => Backend::Other,
        };
        backends.insert(rung.to_string(), kind);
    }
    for section in ["routing", "aging"] {
        for (name, value) in doc
            .get(section)
            .and_then(Value::as_mapping)
            .into_iter()
            .flatten()
        {
            let Some(name) = name.as_str() else { continue };
            let kind_name = if name == "evidence_record" {
                "evidence"
            } else {
                name
            };
            if DROPPED_KINDS.contains(&kind_name) {
                continue;
            }
            let kind = RecordKind::ALL
                .into_iter()
                .find(|kind| kind.as_str() == kind_name);
            if kind.is_none() && kind_name != UNREAD_KIND {
                continue;
            }
            // where canon reads the kind's records; nowhere for a kind it no longer reads
            let placed = kind.map(placement);
            let rung = if section == "routing" {
                value.as_str()
            } else {
                text_of(value, "to")
            };
            let Some(rung) = rung else { continue };
            let field = format!("{section}.{name}");
            match backends.get(rung) {
                Some(Backend::Remote) => warn(
                    field.clone(),
                    format!(
                        "`{field}` sends `{kind_name}` records to `{rung}`, which canon no longer reads: the records stored there are not copied"
                    ),
                ),
                Some(Backend::Git) if placed.is_some_and(|place| place != Placement::Ledger) => {
                    return Err(refuse(format!(
                        "canon.yaml `{field}` sends `{kind_name}` records to a git ledger, but canon keeps them in `{}`; move the records there, delete the entry, then run `canon migrate` again",
                        canon_model::paths::PROGRESS_DB_FILE
                    )));
                }
                Some(Backend::Sqlite)
                    if placed.is_some_and(|place| place != Placement::Progress) =>
                {
                    return Err(refuse(format!(
                        "canon.yaml `{field}` sends `{kind_name}` records to a sqlite file, but canon keeps them in `{FIXED_LEDGER}`; move the records there, delete the entry, then run `canon migrate` again"
                    )));
                }
                _ => {}
            }
        }
    }
    if let Some(backend) = doc
        .get("artifact_store")
        .and_then(|store| text_of(store, "backend"))
        .filter(|backend| *backend != "local")
    {
        return Err(refuse(format!(
            "canon.yaml `artifact_store.backend` is `{backend}`: the bytes the gate reads would not be in `.canon/artifacts`; download them there, delete the key, then run `canon migrate` again"
        )));
    }
    Ok(warnings)
}

fn top_level_key(line: &str) -> Option<&'static str> {
    if line.starts_with([' ', '\t', '#', '\n', '\r']) {
        return None;
    }
    let (key, _) = line.split_once(':')?;
    let key = key.trim().trim_matches(['"', '\'']);
    removed_keys().find(|old| *old == key)
}

/// The text with the blocks of the old keys deleted and `storage:` written, checked against `doc`.
fn edit(text: &str, doc: &Value, writes_storage: bool) -> Result<(String, Vec<Removed>), Refusal> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let storage = crate::init::STORAGE_BLOCK.replace('\n', nl);
    let is_comment = |line: &str| line.trim_start().starts_with('#');
    let is_blank = |line: &str| line.trim().is_empty();
    // a list may stand in the column of its key
    let is_entry = |line: &str| line.starts_with("- ") || line.trim_end() == "-";
    let mut blocks: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let Some(key) = top_level_key(lines[at]) else {
            at += 1;
            continue;
        };
        let floor = blocks.last().map_or(0, |(_, end, _)| *end + 1);
        let mut start = at;
        while start > floor && lines[start - 1].starts_with('#') {
            start -= 1;
        }
        let (mut end, mut clean_gap) = (at, true);
        for (i, line) in lines.iter().enumerate().skip(at + 1) {
            if is_blank(line) || (is_comment(line) && line.starts_with('#')) {
                clean_gap = false;
            } else if is_comment(line) {
                if clean_gap {
                    end = i;
                }
            } else if line.starts_with([' ', '\t']) || is_entry(line) {
                end = i;
                clean_gap = true;
            } else {
                break;
            }
        }
        blocks.push((start, end, key));
        at = end + 1;
    }
    let tiers_at = blocks
        .iter()
        .find(|(_, _, key)| *key == "tiers")
        .map(|(start, _, _)| *start);
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < lines.len() {
        if let Some(&(_, end, _)) = blocks.iter().find(|(start, _, _)| *start == i) {
            if tiers_at == Some(i) && writes_storage {
                out.push_str(&storage);
            }
            i = end + 1;
            continue;
        }
        out.push_str(lines[i]);
        i += 1;
    }
    if tiers_at.is_none() && writes_storage {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(nl);
        }
        out.push_str(&storage);
    }
    let unsafe_edit = || {
        let keys = removed_keys()
            .filter(|key| doc.get(*key).is_some())
            .map(|key| format!("`{key}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let add = if writes_storage {
            " and add `storage: { mode: local, attachments: git }`"
        } else {
            ""
        };
        Refusal::Edit(format!(
            "canon cannot delete the removed keys from canon.yaml line by line (a flow mapping across lines, an anchor or alias used elsewhere, or a key written another way); delete {keys} by hand{add}, then run `canon migrate` again"
        ))
    };
    let after: Value = serde_yaml::from_str(&out).map_err(|_parse_error| unsafe_edit())?;
    let mut expected = doc.clone();
    if let Some(map) = expected.as_mapping_mut() {
        for key in removed_keys() {
            map.remove(key);
        }
        if writes_storage {
            let block: Value = serde_yaml::from_str(crate::init::STORAGE_BLOCK)
                .map_err(|_parse_error| unsafe_edit())?;
            map.insert("storage".into(), block["storage"].clone());
        }
    }
    if after != expected {
        return Err(unsafe_edit());
    }
    StorageConfig::from_yaml(&out).map_err(from_storage_error)?;
    let removed = blocks
        .iter()
        .map(|&(start, end, key)| Removed {
            key,
            first: start + 1,
            last: end + 1,
        })
        .collect();
    Ok((out, removed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "# head\nspecs:\n  roots:\n    - id: root\n      root: .canon/specs\nwrite:\n  promote: auto\n";

    #[test]
    fn the_old_blocks_go_and_storage_takes_the_place_of_tiers() {
        let text = "# head\n\n# about the tiers\ntiers:\n  local: { backend: git, root: .canon/ledger }\n  # trailing\n\n# routing\nrouting:\n  finding: local\naging: {}\nwrite:\n  promote: auto\n";
        let step = plan(text).unwrap();
        assert_eq!(
            step.text,
            "# head\n\nstorage:\n  mode: local\n  attachments: git\n\nwrite:\n  promote: auto\n"
        );
    }

    #[test]
    fn without_tiers_storage_goes_last_and_a_second_run_has_nothing_to_do() {
        let text = format!("{BASE}aging:\n  handoff: {{ after: 30d, to: cold }}");
        let step = plan(&text).unwrap();
        assert_eq!(
            step.text,
            format!("{BASE}storage:\n  mode: local\n  attachments: git\n")
        );
        assert!(plan(&step.text).unwrap().is_empty());
    }

    #[test]
    fn the_handoff_templates_go_with_their_comment_and_no_storage_is_written() {
        let text =
            format!("# the templates\nhandoff_templates:\n  - planning\n\n# the specs\n{BASE}");
        let step = plan(&text).unwrap();
        assert_eq!(step.text, format!("\n# the specs\n{BASE}"));
        assert!(!step.writes_storage);
        assert_eq!(step.removed.len(), 1);
        assert!(plan(&step.text).unwrap().is_empty());
    }

    #[test]
    fn a_list_in_the_column_of_its_key_goes_with_it() {
        let text = format!("handoff_templates:\n- planning\n# a comment\n-\n  design\n{BASE}");
        assert_eq!(plan(&text).unwrap().text, BASE);
    }

    #[test]
    fn an_alias_used_outside_the_removed_block_is_refused() {
        let text = "routing: &r\n  task: hot\nwrite:\n  promote: *r\n";
        assert!(matches!(plan(text), Err(Refusal::Edit(_))));
    }
}
