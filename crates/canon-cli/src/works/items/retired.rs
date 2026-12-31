//! What a `json` source has retired, and where each retired id went.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;

use super::entries::text_of;
use super::reading::Reading;
use super::{invalid, is_item_name, parse_item_id};
use crate::cli_error::CliError;

/// What the source says of one retired id.
#[derive(Debug, Default)]
pub(crate) struct Named {
    /// The texts of `to`, `movedTo` and `newId`: they say where it went, so each that can be an id is one, item or not.
    moved: Vec<String>,
    /// The plain value: an id when it names an item, a retired id or an id a line knows, else a reason.
    plain: Vec<String>,
}

/// The retired ids of one source, by name, each with the words it names.
pub(crate) type Marks = BTreeMap<String, Named>;

/// Adds what the member `name` of the holder at `at` says: a list of ids, a list of entries whose member `key` is the id,
/// or an object by id. An id that can be no item's, one with white space for example, is passed over.
pub(crate) fn read_marks(
    held: &Value,
    name: &str,
    key: &str,
    at: &str,
    marks: &mut Marks,
) -> Result<(), CliError> {
    let mut mark = |id: String, entry: &Value| {
        if is_item_name(&id) {
            named_by(entry, marks.entry(id).or_default());
        }
    };
    match held {
        Value::Null => {}
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                let place = || format!("{at}, `{name}` entry {index}");
                if entry.is_object() {
                    let id = entry.get(key).and_then(text_of).ok_or_else(|| {
                        invalid(
                            &place(),
                            format!("the entry has no `{key}` that is text or a number"),
                        )
                    })?;
                    mark(id, entry);
                } else {
                    let id = text_of(entry).ok_or_else(|| {
                        invalid(
                            &place(),
                            "it is neither a retired id nor an entry that has one",
                        )
                    })?;
                    mark(id, &Value::Null);
                }
            }
        }
        Value::Object(by_id) => {
            for (id, named) in by_id {
                mark(id.clone(), named);
            }
        }
        _ => {
            return Err(invalid(
                &format!("{at}, `{name}`"),
                "it holds neither a list nor an object of retired ids",
            ));
        }
    }
    Ok(())
}

/// Adds to `named` what the entry of a retired id names: its `to`, `movedTo` and `newId`, or its plain value; text or a list
/// of texts.
fn named_by(entry: &Value, named: &mut Named) {
    fn texts(value: &Value) -> impl Iterator<Item = String> + '_ {
        let values = value
            .as_array()
            .map_or(std::slice::from_ref(value), Vec::as_slice);
        values.iter().filter_map(text_of)
    }
    match entry {
        Value::Object(held) => {
            let members = ["to", "movedTo", "newId"].iter();
            let members = members.filter_map(|member| held.get(*member));
            named.moved.extend(members.flat_map(texts));
        }
        value => named.plain.extend(texts(value)),
    }
}

impl Reading<'_> {
    /// Says where each id of `marks` went: the ids its `to`, `movedTo` or `newId` name, and of its plain value those that the
    /// source `source` knows, which are its items (those from `before` on) and the ids it has retired. A plain value that
    /// could be an id and is neither is kept in [`Items::retired_words`](super::Items::retired_words) for the lines to say. How many ids are retired.
    pub(crate) fn retire(&mut self, source: &str, before: usize, marks: &Marks) -> usize {
        let prefix = format!("{source}#");
        let items: HashSet<&str> = self.found.items[before..]
            .iter()
            .filter_map(|item| item.id.strip_prefix(&prefix))
            .collect();
        for (name, named) in marks {
            let (mut to, mut words) = (Vec::new(), Vec::new());
            let moved = named.moved.iter().map(|target| (target, true));
            let plain = named.plain.iter().map(|target| (target, false));
            for (target, is_moved) in moved.chain(plain) {
                let target = target.strip_prefix(&prefix).unwrap_or(target);
                if target == name {
                    continue;
                }
                let is_known = items.contains(target) || marks.contains_key(target);
                let full = if is_known || is_item_name(target) {
                    format!("{prefix}{target}")
                } else if parse_item_id(target).is_ok() {
                    target.to_string()
                } else {
                    continue;
                };
                let held = if is_known || is_moved {
                    &mut to
                } else {
                    &mut words
                };
                if !held.contains(&full) {
                    held.push(full);
                }
            }
            if !words.is_empty() {
                self.found
                    .retired_words
                    .insert(format!("{prefix}{name}"), words);
            }
            self.found.retired.insert(format!("{prefix}{name}"), to);
        }
        marks.len()
    }
}
