//! The items whose sections a brief links, and the places it links where nothing is now.

use canon_model::files::canon_yaml::{HeadingIds, ItemSource};
use canon_model::paths;

use super::entries::is_particles;
use super::reading::Reading;
use super::{is_item_name, OldPlace};
use crate::brief_refs::{cited_words, glob_matches, linked_parts};
use crate::cli_error::CliError;

impl Reading<'_> {
    /// The items whose sections the brief of `change` links, and the places it links where nothing is now; none for a change
    /// without a brief. `all` are the configured sources.
    pub(crate) fn linked(
        &self,
        change: &str,
        all: &[ItemSource],
    ) -> Result<(Vec<String>, Vec<OldPlace>), CliError> {
        let (mut sections, mut old) = (Vec::new(), Vec::new());
        if all.is_empty() || canon_model::ChangeId::parse(change).is_err() {
            return Ok((sections, old));
        }
        let directory = format!("{}/{change}", paths::CHANGES_DIR);
        let path = format!("{directory}/brief.md");
        let text = match canon_store::eio::read_to_string(self.files.repo.join(&path)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((sections, old)),
            Err(e) => return Err(crate::change_read::read_failed(&path, &e)),
        };
        for part in linked_parts(&directory, &text) {
            match self.sections.get(&part) {
                Some(items) => sections.extend(items.iter().cloned()),
                None => old.push(self.old_place(part, all)),
            }
        }
        // the brief is read for them only where an entry takes what briefs say
        let words = self.found.rows.values().any(|row| row.takes_briefs);
        for word in words.then(|| cited_words(&text)).into_iter().flatten() {
            match self.named_row(&word) {
                Some(Ok(row)) => sections.push(row),
                // an id that is on no row now: a line may say where it went
                Some(Err(ids)) => old.push(OldPlace {
                    path: String::new(),
                    anchor: String::new(),
                    ids,
                    is_file_gone: false,
                }),
                None => {}
            }
        }
        Ok((sections, old))
    }

    /// The row `word` names as `<source>#<id>`, of a source whose rows a brief can name; the ids it may mean when no row has
    /// one. Punctuation and a particle written against the id are no part of it.
    fn named_row(&self, word: &str) -> Option<Result<String, Vec<String>>> {
        let (source, name) = word.split_once('#')?;
        let rows = &self.found.rows;
        let of_source = format!("{source}#");
        if !rows
            .iter()
            .any(|(id, row)| row.takes_briefs && id.starts_with(&of_source))
        {
            return None;
        }
        let name = name.trim_end_matches(['.', ':', '!', '?', '_', '-']);
        // the whole word, then what is before particles, the longest first
        let heads = name
            .char_indices()
            .rev()
            .map(|(at, _)| at)
            .filter(|at| *at > 0 && is_particles(&name[*at..]));
        let ids: Vec<String> = std::iter::once(name.len())
            .chain(heads)
            .map(|end| &name[..end])
            .filter(|head| is_item_name(head))
            .map(|head| format!("{of_source}{head}"))
            .collect();
        match ids
            .iter()
            .position(|id| rows.get(id).is_some_and(|row| row.takes_briefs))
        {
            Some(at) => ids.into_iter().nth(at).map(Ok),
            None if ids.is_empty() => None,
            None => Some(Err(ids)),
        }
    }

    fn old_place(&self, (path, anchor): (String, String), all: &[ItemSource]) -> OldPlace {
        let ids: Vec<String> = all
            .iter()
            .filter(|source| {
                source
                    .headings
                    .as_deref()
                    .is_some_and(|glob| glob_matches(glob, &path))
            })
            .map(|source| match source.ids {
                None => format!("{}#{anchor}", source.id),
                Some(HeadingIds::File) => format!("{}#{path}/{anchor}", source.id),
            })
            .collect();
        let is_file_gone = ids.is_empty()
            && self
                .files
                .text(&path)
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        OldPlace {
            path,
            anchor,
            ids,
            is_file_gone,
        }
    }
}
