//! `json` sources: the entries of a list, the members they name and the item each one is.

use std::rc::Rc;

use canon_model::files::canon_yaml::ItemSource;
use serde_json::Value;

use super::reading::Reading;
use super::retired::{Marks, read_marks};
use super::{Item, SourceRow, invalid, is_item_name};
use crate::cli_error::CliError;

/// The text of a member that is text or a number.
pub(crate) fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// The member `name` of the entry at `at`; `None` when it has none.
pub(crate) fn member(entry: &Value, name: &str, at: &str) -> Result<Option<String>, CliError> {
    match entry.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => text_of(value)
            .map(Some)
            .ok_or_else(|| invalid(at, format!("`{name}` is neither text nor a number"))),
    }
}

/// The particles that Korean and Japanese write against a word: after an id, some of them alone are no part of it.
const PARTICLES: [&str; 61] = [
    "을", "를", "이", "가", "은", "는", "의", "에", "도", "만", "와", "과", "로", "으로", "에서",
    "에게", "께", "께서", "한테", "부터", "까지", "처럼", "보다", "마다", "조차", "마저", "뿐",
    "랑", "이랑", "나", "이나", "든", "이든", "라", "이라", "고", "이고", "며", "이며", "야",
    "이야", "란", "이란", "인", "임", "이다", "서", "の", "を", "は", "が", "に", "で", "と", "も",
    "へ", "や", "から", "まで", "より", "など",
];

/// Whether `text` is particles and nothing else.
pub(crate) fn is_particles(text: &str) -> bool {
    text.is_empty()
        || PARTICLES
            .iter()
            .any(|particle| text.strip_prefix(particle).is_some_and(is_particles))
}

/// The scenario ids the member `name` of the entry at `at` lists; none when it has none.
fn listed_scenarios(entry: &Value, name: &str, at: &str) -> Result<Vec<String>, CliError> {
    let ids = match entry.get(name) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(ids)) => ids.iter().map(Value::as_str).collect::<Option<Vec<_>>>(),
        Some(_) => None,
    };
    let ids = ids.ok_or_else(|| invalid(at, format!("`{name}` is no list of scenario ids")))?;
    Ok(ids.into_iter().map(str::to_string).collect())
}

/// Whether the member `name` of the entry at `at` says that something is still missing: a text, a list or an object that is
/// not empty.
fn holds_something(entry: &Value, name: &str, at: &str) -> Result<bool, CliError> {
    match entry.get(name) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::String(text)) => Ok(!text.is_empty()),
        Some(Value::Array(entries)) => Ok(!entries.is_empty()),
        Some(Value::Object(members)) => Ok(!members.is_empty()),
        Some(Value::Bool(_) | Value::Number(_)) => Err(invalid(
            at,
            format!(
                "`{name}` says what is still missing, and it is a number or a boolean: write a text, a list or nothing"
            ),
        )),
    }
}

/// Whether two paths of the settings are one file.
fn same_file(one: &str, other: &str) -> bool {
    one.trim_start_matches("./") == other.trim_start_matches("./")
}

/// `list` at its `*`: the pointer of the list before it, and the one from each entry of that list on.
fn at_star<'l>(list: &'l str, place: &str) -> Result<Option<(&'l str, &'l str)>, CliError> {
    let mut stars = list
        .match_indices("/*")
        .map(|(at, star)| (at, &list[at + star.len()..]))
        .filter(|(_, rest)| rest.is_empty() || rest.starts_with('/'));
    match (stars.next(), stars.next()) {
        (None, _) => Ok(None),
        (Some((at, rest)), None) => Ok(Some((&list[..at], rest))),
        _ => Err(invalid(
            place,
            format!(
                "`{list}` holds two `*`: the lists inside the entries of one list are all that is read"
            ),
        )),
    }
}

impl Reading<'_> {
    /// Reads the entries of the JSON file at `path`; how many ids the source has retired, when it names where they are.
    pub(crate) fn entries(
        &mut self,
        source: &ItemSource,
        path: &str,
        place: &str,
        all: &[ItemSource],
    ) -> Result<Option<usize>, CliError> {
        let document = self.document(path, &format!("{place}.json"))?;
        let list = source.list.as_deref().unwrap_or_default();
        let star = at_star(list, &format!("{place}.list"))?;
        if star.is_some() && source.parent.is_some() {
            return Err(invalid(
                &format!("{place}.parent"),
                "a source with a `*` in `list` has no `parent`: what is above an item is the row it is in",
            ));
        }
        let outer = star.map_or(list, |(outer, _)| outer);
        let Some(rows) = document.pointer(outer).and_then(Value::as_array) else {
            return Err(invalid(
                &format!("{place}.list"),
                format!("`{path}` holds no list at `{outer}`"),
            ));
        };
        let before = self.found.items.len();
        if let Some((_, inner)) = star {
            // the source that reads the rows themselves, whose items are above those inside them
            let of_rows = all.iter().find(|of| {
                of.json.as_deref().is_some_and(|json| same_file(json, path))
                    && of.list.as_deref().unwrap_or_default() == outer
            });
            let mut is_held = rows.is_empty();
            for (index, row) in rows.iter().enumerate() {
                let entries = match row.pointer(inner) {
                    None | Some(Value::Null) => continue,
                    Some(Value::Array(entries)) => entries,
                    Some(_) => {
                        return Err(invalid(
                            &format!("{path} {outer}/{index}{inner}"),
                            "it is no list",
                        ));
                    }
                };
                is_held = true;
                let above = of_rows.and_then(|of| {
                    let name = row.get(of.item.as_deref().unwrap_or("id"))?;
                    Some(format!("{}#{}", of.id, text_of(name)?))
                });
                for (within, entry) in entries.iter().enumerate() {
                    let pointer = format!("{outer}/{index}{inner}/{within}");
                    self.entry(source, path, pointer, entry, above.clone())?;
                }
            }
            if !is_held {
                return Err(invalid(
                    &format!("{place}.list"),
                    format!(
                        "no entry of the list at `{outer}` in `{path}` holds a list at `{inner}`"
                    ),
                ));
            }
        } else {
            for (index, entry) in rows.iter().enumerate() {
                let pointer = format!("{list}/{index}");
                let above = match &source.parent {
                    Some(parent) => member(entry, parent, &format!("{path} {pointer}"))?,
                    None => None,
                };
                let above = above.map(|above| {
                    if above.contains('#') {
                        above
                    } else {
                        format!("{}#{above}", source.id)
                    }
                });
                self.entry(source, path, pointer, entry, above)?;
            }
        }
        let Some(members) = &source.retired else {
            return Ok(None);
        };
        let key = source.item.as_deref().unwrap_or("id");
        let mut marks = Marks::new();
        let on_rows = star.map(|_| {
            rows.iter()
                .enumerate()
                .map(|(index, row)| (row, format!("{path} {outer}/{index}")))
        });
        let at_the_top = std::iter::once((document.as_ref(), path.to_string()));
        for (holder, at) in on_rows.into_iter().flatten().chain(at_the_top) {
            for name in members.as_slice() {
                if let Some(held) = holder.get(name) {
                    read_marks(held, name, key, &at, &mut marks)?;
                }
            }
        }
        Ok(Some(self.retire(&source.id, before, &marks)))
    }

    /// The JSON file at `path`.
    fn document(&mut self, path: &str, place: &str) -> Result<Rc<Value>, CliError> {
        if let Some(document) = self.documents.get(path) {
            return Ok(Rc::clone(document));
        }
        let text = self.files.read(path, place)?;
        let document: Rc<Value> = Rc::new(
            serde_json::from_str(&text)
                .map_err(|e| invalid(path, format!("it is not JSON: {e}")))?,
        );
        self.documents
            .insert(path.to_string(), Rc::clone(&document));
        Ok(document)
    }

    /// Takes the entry at `pointer` of the file at `path` as an item.
    pub(crate) fn entry(
        &mut self,
        source: &ItemSource,
        path: &str,
        pointer: String,
        entry: &Value,
        above: Option<String>,
    ) -> Result<(), CliError> {
        let at = format!("{path} {pointer}");
        let required = |name: &str| {
            member(entry, name, &at)?
                .ok_or_else(|| invalid(&at, format!("the entry has no `{name}`")))
        };
        let key = source.item.as_deref().unwrap_or("id");
        let name = required(key)?;
        if !is_item_name(&name) {
            return Err(invalid(
                &at,
                format!(
                    "`{key}` is `{name}`, which is no id of an item: it is empty or holds white space, a `#` or a control character"
                ),
            ));
        }
        let title = match &source.title {
            Some(member) => required(member)?,
            None => name.clone(),
        };
        let id = format!("{}#{name}", source.id);
        let takes_briefs = source.built_by.is_some() || source.scenarios.is_some();
        if takes_briefs || source.open_while.is_some() {
            let row = SourceRow {
                is_by_scenarios: source.built_by.is_some(),
                takes_briefs,
                listed: match &source.scenarios {
                    Some(member) => listed_scenarios(entry, member, &at)?,
                    None => Vec::new(),
                },
                still_open: match &source.open_while {
                    Some(member) => holds_something(entry, member, &at)?.then(|| member.clone()),
                    None => None,
                },
                ..SourceRow::default()
            };
            self.found.rows.insert(id.clone(), row);
        }
        self.found.items.push(Item {
            id,
            source: source.id.clone(),
            title,
            above: above.into_iter().collect(),
            path: Some(path.to_string()),
            line: None,
            pointer: Some(pointer),
        });
        Ok(())
    }
}
