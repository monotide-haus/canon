//! Reading the items of a repository, at the working tree or a commit, checking them and picking some.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use canon_model::files::canon_yaml::{ItemSource, ItemsSection};
use canon_store::code_commit;

use super::files::{Files, blob};
use super::reading::{Reading, Sections};
use super::{Item, Items, LeftOut, SCENARIOS, STANDING, invalid};
use crate::cli_error::{CliError, refused};

/// `items.sources` of the `canon.yaml` in `repo`, or of the one `commit` has; a commit without one names no source.
pub(crate) fn configured(repo: &Path, commit: Option<&str>) -> Result<Vec<ItemSource>, CliError> {
    let now = || canon_store::eio::read_to_string(repo.join("canon.yaml"));
    let read = match commit {
        None => now(),
        Some(commit) => match blob(repo, commit, "canon.yaml") {
            // on a server the settings are no file of the code
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound && code_commit::named().is_some() =>
            {
                now()
            }
            read => read,
        },
    };
    let text = match read {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(crate::read_cause::config_error(format!(
                "canon.yaml could not be read: {e}"
            )));
        }
    };
    let document = crate::one_answer::parse_config(&text)
        .map_err(|e| crate::read_cause::config_error(format!("canon.yaml is not YAML: {e}")))?;
    let section: Option<ItemsSection> = document
        .get("items")
        .map(|section| serde_yaml::from_value(section.clone()))
        .transpose()
        .map_err(|e| {
            crate::read_cause::config_error(format!("canon.yaml `items:` is malformed: {e}"))
        })?
        .flatten();
    Ok(section.unwrap_or_default().sources)
}

impl Items {
    /// Whether `canon.yaml` names a source `issues`: an `issues#<number>` is then looked up like any other item.
    pub(crate) fn has_issue_source(&self) -> bool {
        self.names_issues
    }

    /// The items of the repository at `repo`.
    ///
    /// # Errors
    /// `ITEM_SOURCE_INVALID` for a source that cannot be read as it is configured, an id on two items, or an entry whose
    /// parent is no item or is below itself.
    pub fn read(repo: &Path) -> Result<Items, CliError> {
        let (items, left_out) = Items::read_apart(repo)?;
        match left_out.into_iter().next() {
            Some(first) => Err(first.error),
            None => Ok(items),
        }
    }

    /// The items of the sources that can be read, and the sources that cannot, so that one of them hides no other.
    ///
    /// # Errors
    /// The settings or the list of files cannot be read, so no source can.
    pub fn read_apart(repo: &Path) -> Result<(Items, Vec<LeftOut>), CliError> {
        Items::read_files(repo, None)
    }

    /// [`Self::read_apart`] with the settings and the files as `commit` has them. The scenarios and their briefs are those of
    /// now, so an item of the commit has below it the scenarios whose briefs still link it.
    ///
    /// # Errors
    /// As [`Self::read_apart`], and when git does not know the commit.
    pub fn read_apart_at(repo: &Path, commit: &str) -> Result<(Items, Vec<LeftOut>), CliError> {
        Items::read_files(repo, Some(commit))
    }

    fn read_files(repo: &Path, commit: Option<&str>) -> Result<(Items, Vec<LeftOut>), CliError> {
        let configured = configured(repo, commit)?;
        let mut reading = Reading {
            files: match commit {
                Some(commit) => Files::of_commit(repo, commit)?,
                None => Files::new(repo)?,
            },
            found: Items::default(),
            sections: Sections::new(),
            documents: HashMap::new(),
        };
        let mut left_out: Vec<LeftOut> = Vec::new();
        let mut seen = HashSet::from([SCENARIOS, STANDING]);
        for (index, source) in configured.iter().enumerate() {
            let place = format!("canon.yaml `items.sources[{index}]`");
            let read = if seen.insert(&source.id) {
                reading.source(source, &place, &configured)
            } else {
                Err(invalid(
                    &place,
                    format!(
                        "the id `{}` is another source's; `{SCENARIOS}` and `{STANDING}` are canon's own",
                        source.id
                    ),
                ))
            };
            if let Err(error) = read {
                reading.leave_out(&source.id, error, &mut left_out);
            }
        }
        if let Err(error) = reading.scenarios(&configured) {
            reading.leave_out(SCENARIOS, error, &mut left_out);
        }
        reading.standing();
        reading.found.names_issues = configured.iter().any(|source| source.id == "issues");
        while let Err((source, error)) = reading.found.check(&left_out) {
            reading.leave_out(&source, error, &mut left_out);
        }
        Ok((reading.found, left_out))
    }

    /// Refuses an id on two items, an item above that is none, and an item above itself; with the source that holds it.
    /// An item above that is of a source left out may be there, so it is no reason to leave out another.
    fn check(&self, left_out: &[LeftOut]) -> Result<(), (String, CliError)> {
        let mut by_id: HashMap<&str, &Item> = HashMap::with_capacity(self.items.len());
        for item in &self.items {
            if let Some(first) = by_id.insert(&item.id, item) {
                return Err((
                    item.source.clone(),
                    invalid(
                        &item.place(),
                        format!(
                            "the id `{}` is on another item too, at {}",
                            item.id,
                            first.place()
                        ),
                    ),
                ));
            }
        }
        for item in self.items.iter().filter(|item| item.pointer.is_some()) {
            let mut on_the_way = HashSet::from([item.id.as_str()]);
            let mut at = item;
            while let Some(above) = at.above.first() {
                let Some(up) = by_id.get(above.as_str()) else {
                    let source = above.split('#').next().unwrap_or_default();
                    if left_out.iter().any(|held| held.source == source) {
                        break;
                    }
                    return Err((
                        at.source.clone(),
                        invalid(&at.place(), format!("its parent `{above}` is no item")),
                    ));
                };
                at = up;
                if !on_the_way.insert(&at.id) {
                    return Err((
                        item.source.clone(),
                        invalid(
                            &item.place(),
                            format!("the parents of `{}` lead back to `{}`", item.id, at.id),
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    /// The ids of the items below `id`, at any depth.
    pub fn below(&self, id: &str) -> HashSet<&str> {
        let mut right_below: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for item in &self.items {
            for above in &item.above {
                right_below.entry(above).or_default().push(&item.id);
            }
        }
        let mut found = HashSet::new();
        let mut open = vec![id];
        while let Some(at) = open.pop() {
            for below in right_below.get(at).into_iter().flatten() {
                if found.insert(*below) {
                    open.push(below);
                }
            }
        }
        found
    }

    /// The items of `source`, and of them those below the item `below`; the sources they come from.
    pub(crate) fn select(
        mut self,
        source: Option<&str>,
        below: Option<&str>,
    ) -> Result<Items, CliError> {
        if let Some(id) = source
            && !self.sources.iter().any(|held| held.id == id)
        {
            return Err(
                refused("ITEM_NOT_FOUND", format!("there is no source `{id}`"))
                    .field("/source")
                    .expected(self.sources.iter().map(|held| held.id.clone())),
            );
        }
        if let Some(id) = below {
            if !self.items.iter().any(|item| item.id == id) {
                return Err(
                    refused("ITEM_NOT_FOUND", format!("there is no item `{id}`"))
                        .field("/below")
                        .hint(atip::Hint::text(
                            "`canon items list` shows the items there are",
                        )),
                );
            }
            let kept: HashSet<String> = self.below(id).into_iter().map(str::to_string).collect();
            self.items.retain(|item| kept.contains(&item.id));
        }
        if let Some(id) = source {
            self.items.retain(|item| item.source == id);
            self.sources.retain(|held| held.id == id);
        }
        Ok(self)
    }
}
