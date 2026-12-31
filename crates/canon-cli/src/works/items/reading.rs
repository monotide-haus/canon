//! The read of the configured sources, one at a time: a source that fails is left out; heading sources and the standing
//! subjects.

use std::collections::HashMap;
use std::rc::Rc;

use canon_model::files::canon_yaml::{HeadingIds, ItemSource};
use serde_json::Value;

use super::files::Files;
use super::{Item, Items, LeftOut, STANDING, SUBJECTS, Source, SourceKind, invalid, is_item_name};
use crate::brief_refs::{anchors_of, headings_of, id_at_end};
use crate::cli_error::CliError;

/// The section of an anchor: the item it is in, by the file and the anchor's name.
pub(crate) type Sections = HashMap<(String, String), Vec<String>>;

/// The items the configured sources hold, while they are read.
pub(crate) struct Reading<'r> {
    pub(crate) files: Files<'r>,
    pub(crate) found: Items,
    pub(crate) sections: Sections,
    /// The JSON files read so far, by their path: several sources read lists of one file.
    pub(crate) documents: HashMap<String, Rc<Value>>,
}

impl Reading<'_> {
    /// Takes away what was read of `source`.
    pub(crate) fn leave_out(&mut self, source: &str, error: CliError, left_out: &mut Vec<LeftOut>) {
        self.found.items.retain(|item| item.source != source);
        self.found
            .rows
            .retain(|id, _| id.split_once('#').is_none_or(|(of, _)| of != source));
        self.found.sources.retain(|held| held.id != source);
        for items in self.sections.values_mut() {
            items.retain(|item| item.split_once('#').is_none_or(|(of, _)| of != source));
        }
        self.found
            .retired
            .retain(|id, _| id.split_once('#').is_none_or(|(of, _)| of != source));
        self.found
            .retired_words
            .retain(|id, _| id.split_once('#').is_none_or(|(of, _)| of != source));
        left_out.push(LeftOut {
            source: source.to_string(),
            error,
        });
    }

    /// Reads `source`, one of the sources `all`.
    pub(crate) fn source(
        &mut self,
        source: &ItemSource,
        place: &str,
        all: &[ItemSource],
    ) -> Result<(), CliError> {
        let before = self.found.items.len();
        let (kind, headings_without_id, retired) = match (&source.headings, &source.json) {
            (Some(glob), None) => {
                for (key, is_given) in [
                    ("list", source.list.is_some()),
                    ("item", source.item.is_some()),
                    ("title", source.title.is_some()),
                    ("parent", source.parent.is_some()),
                    ("retired", source.retired.is_some()),
                    ("built_by", source.built_by.is_some()),
                    ("scenarios", source.scenarios.is_some()),
                    ("open_while", source.open_while.is_some()),
                ] {
                    if is_given {
                        return Err(invalid(
                            &format!("{place}.{key}"),
                            "only a `json` source has this key",
                        ));
                    }
                }
                let without = self.headings(source, glob, &format!("{place}.headings"))?;
                (SourceKind::Headings, Some(without), None)
            }
            (None, Some(path)) => {
                if source.ids.is_some() {
                    return Err(invalid(
                        &format!("{place}.ids"),
                        "only a `headings` source has this key",
                    ));
                }
                if let Some(other) = source.built_by.as_ref().filter(|by| *by != "scenarios") {
                    return Err(invalid(
                        &format!("{place}.built_by"),
                        format!("`{other}` is no way to be built: the one value is `scenarios`"),
                    ));
                }
                let retired = self.entries(source, path, place, all)?;
                (SourceKind::Json, None, retired)
            }
            _ => {
                return Err(invalid(
                    place,
                    "a source has either `headings` or `json`, and not both",
                ));
            }
        };
        self.found.sources.push(Source {
            id: source.id.clone(),
            kind,
            items: self.found.items.len() - before,
            headings_without_id,
            retired,
        });
        Ok(())
    }

    /// Reads the headings of the files `glob` matches; how many of them carry no id.
    pub(crate) fn headings(
        &mut self,
        source: &ItemSource,
        glob: &str,
        place: &str,
    ) -> Result<usize, CliError> {
        let mut without = 0;
        for path in self.files.matching(glob, place)? {
            let text = self.files.read(&path, place)?;
            let headings = headings_of(&text);
            let mut around: Vec<(usize, String)> = Vec::new();
            // the innermost item at each heading: the heading itself, or the item around it
            let mut item_at: Vec<(usize, Option<String>)> = Vec::with_capacity(headings.len());
            for heading in headings {
                around.retain(|(level, _)| *level < heading.level);
                let Some(name) = heading.id else {
                    without += 1;
                    item_at.push((heading.line, around.last().map(|(_, id)| id.clone())));
                    continue;
                };
                let line = heading.line + 1;
                if let Some((_, other)) = id_at_end(&heading.title) {
                    return Err(invalid(
                        &format!("{path}:{line}"),
                        format!(
                            "the heading ends in two ids, `{{#{other}}}` and `{{#{name}}}`: an item has one"
                        ),
                    ));
                }
                if !is_item_name(&name) {
                    return Err(invalid(
                        &format!("{path}:{line}"),
                        format!(
                            "`{{#{name}}}` is no id of an item: it holds a `#` or a control character"
                        ),
                    ));
                }
                let id = match source.ids {
                    None => format!("{}#{name}", source.id),
                    Some(HeadingIds::File) if is_item_name(&path) => {
                        format!("{}#{path}/{name}", source.id)
                    }
                    Some(HeadingIds::File) => {
                        return Err(invalid(
                            &format!("{path}:{line}"),
                            "`ids: file` puts the path of the file into the id, and this path holds white space, a `#` or a control character",
                        ));
                    }
                };
                self.found.items.push(Item {
                    title: if heading.title.is_empty() {
                        name
                    } else {
                        heading.title
                    },
                    above: around
                        .last()
                        .map(|(_, id)| id.clone())
                        .into_iter()
                        .collect(),
                    id: id.clone(),
                    source: source.id.clone(),
                    path: Some(path.clone()),
                    line: Some(line),
                    pointer: None,
                });
                around.push((heading.level, id.clone()));
                item_at.push((heading.line, Some(id)));
            }
            for (anchor, line) in anchors_of(&text) {
                let at = item_at.partition_point(|(heading, _)| *heading <= line);
                // an anchor outside every item is held too: a link to it is no link to an old place
                let section = self.sections.entry((path.clone(), anchor)).or_default();
                if let Some((_, Some(item))) = at.checked_sub(1).and_then(|at| item_at.get(at)) {
                    section.push(item.clone());
                }
            }
        }
        Ok(without)
    }

    pub(crate) fn standing(&mut self) {
        self.found
            .items
            .extend(SUBJECTS.iter().map(|(name, title)| Item {
                id: format!("{STANDING}#{name}"),
                source: STANDING.to_string(),
                title: (*title).to_string(),
                above: Vec::new(),
                path: None,
                line: None,
                pointer: None,
            }));
        self.found.sources.push(Source {
            id: STANDING.to_string(),
            kind: SourceKind::Standing,
            items: SUBJECTS.len(),
            headings_without_id: None,
            retired: None,
        });
    }
}
