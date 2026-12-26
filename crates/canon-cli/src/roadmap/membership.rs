//! Which milestones a work belongs to (0.67 F5). Nobody writes it down: a milestone names the work in `links.works` or
//! `links.chains`, or counts an item the work is about. It counts what its state counts ([`super::count`]) and the scenarios
//! below that.
//!
//! The roadmaps asked are those of the repositories of the work's items and that of the repository that records the work. The
//! run reads that of its own repository from the files, once. Of another repository it has none of them, so whoever brings a
//! repository up to date notes what its roadmap says ([`bring`]).
//!
//! `none` is said only when all of that was read and nothing applies.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use canon_model::files::canon_yaml::RoadmapWorks;
use rusqlite::{params, OptionalExtension as _};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::count::{count, Tree, Unread};
use super::{load_roadmap_section, milestones};
use crate::cli_error::{failed, CliError};
use crate::items::{scenarios, Fate, Lines};
use crate::works::compare::ItemRef;
use crate::works::db::DbError;
use crate::works::find::{self, Found};
use crate::works::items::Items;
use crate::works::place::Place;

/// What a work is asked for by when it belongs to no milestone.
const NONE: &str = "none";
/// And when nobody can say.
const UNKNOWN: &str = "unknown";

/// A milestone a work belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkMilestone {
    /// The repository whose roadmap has it.
    pub repository: String,
    pub id: String,
    pub title: String,
}

/// What was not read, so that there may be more milestones than are named.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MilestonesUnknown {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_read: Vec<Unread>,
    /// How many repositories the caller may not read, or that the server does not keep. Nothing else is said of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_repositories: Option<usize>,
}

/// The milestones of a work. Both members are absent when everything was read and none applies.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Membership {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<WorkMilestone>,
    /// Present when not everything that could name a milestone was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestones_unknown: Option<MilestonesUnknown>,
}

impl Membership {
    /// Whether it is one of those `--milestone <wanted>` asks for.
    pub(crate) fn is_of(&self, wanted: &str) -> bool {
        match wanted {
            NONE => self.milestones.is_empty() && self.milestones_unknown.is_none(),
            UNKNOWN => self.milestones_unknown.is_some(),
            id => self.milestones.iter().any(|held| held.id == id),
        }
    }

    /// The line of the text of a work; `None` when there is nothing to say.
    pub(crate) fn text(&self, here: &str) -> Option<String> {
        let mut said: Vec<String> = self
            .milestones
            .iter()
            .map(|held| match held.repository == here {
                true => format!("{} ({})", held.id, held.title),
                false => format!("{}:{} ({})", held.repository, held.id, held.title),
            })
            .collect();
        if let Some(unknown) = &self.milestones_unknown {
            said.extend(
                unknown
                    .not_read
                    .iter()
                    .map(|out| format!("unknown, {} was not read: {}", out.name, out.reason)),
            );
            if let Some(count) = unknown.closed_repositories {
                said.push(format!("unknown, {count} repositories you may not read"));
            }
        }
        (!said.is_empty()).then(|| said.join("; "))
    }
}

/// What the files of one repository say that decides it.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Noted {
    /// `roadmap.works: require`.
    require: bool,
    /// By their `order`.
    milestones: Vec<NotedMilestone>,
    /// Why there may be more than the above says.
    unread: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NotedMilestone {
    id: String,
    title: String,
    /// The members of `links.works` and `links.chains`.
    works: Vec<String>,
    /// Every name of every item and scenario it counts.
    items: BTreeSet<String>,
}

/// What the roadmap in `repo`, the repository `here`, says of its `items`. `left_out` are the sources of items that do not
/// read, each with why. It refuses nothing: what cannot be read is noted.
fn of_files(repo: &Path, here: &str, items: &Items, left_out: &[(String, String)]) -> Noted {
    let mut noted = Noted::default();
    let section = match load_roadmap_section(repo) {
        Ok(section) => section,
        Err(error) => {
            noted.unread.push(error.to_string());
            return noted;
        }
    };
    noted.require = section
        .as_ref()
        .is_some_and(|section| section.works == Some(RoadmapWorks::Require));
    let roadmap = match milestones::roadmap(repo) {
        Ok(Some(roadmap)) => roadmap,
        // a repository that says nothing of a roadmap and has no file at the usual path has none
        Ok(None) => {
            if section.is_some() {
                noted
                    .unread
                    .push("there is no roadmap at the path canon.yaml gives it".to_string());
            }
            return noted;
        }
        Err(error) => {
            noted.unread.push(error.to_string());
            return noted;
        }
    };
    if roadmap.is_empty() {
        return noted;
    }
    let lines = match Lines::read(repo) {
        Ok(lines) => lines.marked(items),
        Err(error) => {
            noted.unread.push(error.to_string());
            Lines::default()
        }
    };
    noted.unread.extend(
        lines
            .unread()
            .into_iter()
            .map(|(file, why)| format!("the line `{file}` about an item does not read: {why}")),
    );
    noted.unread.extend(
        left_out
            .iter()
            .map(|(source, why)| format!("the source of items `{source}` does not read: {why}")),
    );
    let tree = Tree::of(&items.items);
    let below = scenarios::below(items, &lines);
    let is_dropped = |id: &str| lines.dropped(id).is_some() || lines.is_retired(id);
    for milestone in roadmap {
        let links = &milestone.links;
        let mut counted = Vec::new();
        for name in &links.items {
            let item = ItemRef::parse(name, here);
            // as for its state, a milestone counts the items of its own repository
            if item.repository != here {
                continue;
            }
            if matches!(lines.fate(&item.item), Fate::Unknown) {
                noted.unread.push(format!(
                    "`{name}`: the lines about it lead back to where they began"
                ));
            }
            counted.extend(count(&item.item, &tree, &lines, &is_dropped).0);
        }
        let mut names = BTreeSet::new();
        for id in &counted {
            let became = lines.became(id).into_iter().map(|(from, _)| from);
            for name in lines.names(id).into_iter().chain(became) {
                names.insert(name.to_string());
                let mut under: Vec<&str> = below
                    .get(name)
                    .into_iter()
                    .flatten()
                    .map(String::as_str)
                    .collect();
                while let Some(scenario) = under.pop() {
                    if !names.insert(scenario.to_string()) {
                        continue;
                    }
                    // what superseded a scenario of an entry stands in its place
                    if items.rows.contains_key(name) {
                        under.extend(
                            items
                                .closed
                                .get(scenario)
                                .into_iter()
                                .flatten()
                                .map(String::as_str),
                        );
                    }
                }
            }
        }
        noted.milestones.push(NotedMilestone {
            works: links.works.iter().chain(&links.chains).cloned().collect(),
            id: milestone.id,
            title: milestone.title,
            items: names,
        });
    }
    noted
}

fn broken(error: &serde_json::Error) -> CliError {
    failed(
        "INTERNAL",
        format!("what is noted of a roadmap cannot be read or written: {error}"),
    )
}

fn held(place: &Place, repository: &str) -> Result<Option<String>, DbError> {
    let mut held = place.db.conn().prepare_cached(
        "SELECT noted FROM roadmap JOIN repository ON repository.id = roadmap.repository WHERE repository.name = ?1",
    )?;
    Ok(held.query_row([repository], |row| row.get(0)).optional()?)
}

/// [`of_files`] of the repository of `place`, whose `items` the run has read and indexed.
fn of_here(place: &Place, items: &Items) -> Result<Noted, DbError> {
    let left_out = place
        .db
        .conn()
        .prepare_cached(
            "SELECT source, reason FROM left_out JOIN repository ON repository.id = left_out.repository
             WHERE repository.name = ?1 ORDER BY source",
        )?
        .query_map([&place.here], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(of_files(&place.repo, &place.here, items, &left_out))
}

/// Brings what is noted of the roadmap of this repository up to date with its files.
///
/// # Errors
/// The database cannot be used.
pub(crate) fn bring(place: &Place, items: &Items) -> Result<(), CliError> {
    let now = of_here(place, items)?;
    let now = serde_json::to_string(&now).map_err(|error| broken(&error))?;
    if held(place, &place.here)?.as_ref() == Some(&now) {
        return Ok(());
    }
    place
        .db
        .conn()
        .execute(
            "INSERT INTO roadmap (repository, noted) SELECT id, ?2 FROM repository WHERE name = ?1
             ON CONFLICT (repository) DO UPDATE SET noted = excluded.noted",
            params![place.here, now],
        )
        .map_err(DbError::from)?;
    Ok(())
}

/// The roadmap of a repository, as a run asks it.
#[derive(Default)]
struct Roadmap {
    require: bool,
    milestones: Vec<WorkMilestone>,
    /// The places in `milestones` of those that count an item.
    by_item: HashMap<String, Vec<usize>>,
    /// And of those that name the work of a row.
    by_work: HashMap<i64, Vec<usize>>,
    /// And of those that name an id no work has yet.
    by_name: HashMap<String, Vec<usize>>,
    not_read: Vec<Unread>,
    /// Whether the caller may not read the repository.
    is_closed: bool,
}

impl Roadmap {
    fn not_read(repository: &str, reason: impl Into<String>) -> Roadmap {
        Roadmap {
            not_read: vec![Unread {
                name: repository.to_string(),
                reason: reason.into(),
            }],
            ..Roadmap::default()
        }
    }

    fn of(place: &Place, repository: &str, noted: Noted) -> Result<Roadmap, CliError> {
        let mut roadmap = Roadmap {
            require: noted.require,
            not_read: noted
                .unread
                .into_iter()
                .map(|reason| Unread {
                    name: repository.to_string(),
                    reason,
                })
                .collect(),
            ..Roadmap::default()
        };
        for (at, milestone) in noted.milestones.into_iter().enumerate() {
            for item in milestone.items {
                roadmap.by_item.entry(item).or_default().push(at);
            }
            for name in milestone.works {
                match find::named(place, repository, &name)? {
                    Some(key) => roadmap.by_work.entry(key).or_default().push(at),
                    None => roadmap.by_name.entry(name).or_default().push(at),
                }
            }
            roadmap.milestones.push(WorkMilestone {
                repository: repository.to_string(),
                id: milestone.id,
                title: milestone.title,
            });
        }
        Ok(roadmap)
    }
}

/// The roadmaps one run asks, each read once.
pub(crate) struct Roadmaps<'p> {
    place: &'p Place,
    read: BTreeMap<String, Roadmap>,
}

impl<'p> Roadmaps<'p> {
    pub(crate) fn new(place: &'p Place) -> Roadmaps<'p> {
        Roadmaps {
            place,
            read: BTreeMap::new(),
        }
    }

    fn roadmap(&self, repository: &str) -> Result<Roadmap, CliError> {
        let place = self.place;
        let covered = place.covered.iter().find(|held| held.name == repository);
        let covered = match covered {
            Some(covered) if covered.readable => covered,
            // one that is not there is not told from one that may not be read
            _ if place.served => {
                return Ok(Roadmap {
                    is_closed: true,
                    ..Roadmap::default()
                })
            }
            _ => {
                return Ok(Roadmap::not_read(
                    repository,
                    "no canon server says what that repository holds",
                ))
            }
        };
        if let Some(why) = &covered.not_ready {
            return Ok(Roadmap::not_read(repository, why.as_str()));
        }
        let noted = if repository == place.here {
            of_here(place, &place.items)?
        } else {
            match held(place, repository)? {
                Some(noted) => serde_json::from_str(&noted).map_err(|error| broken(&error))?,
                None => {
                    return Ok(Roadmap::not_read(
                        repository,
                        "the server has not read its roadmap yet",
                    ))
                }
            }
        };
        Roadmap::of(place, repository, noted)
    }

    fn ensure(&mut self, repository: &str) -> Result<(), CliError> {
        if !self.read.contains_key(repository) {
            let roadmap = self.roadmap(repository)?;
            self.read.insert(repository.to_string(), roadmap);
        }
        Ok(())
    }

    /// The milestones of a work recorded in `record` that is about `targets`. `key` is the row of one that is there; one that
    /// is being opened is named by `id` alone.
    ///
    /// # Errors
    /// The database cannot be used.
    pub(crate) fn judge(
        &mut self,
        record: &str,
        key: Option<i64>,
        id: &str,
        targets: &[ItemRef],
    ) -> Result<Membership, CliError> {
        let items = targets.iter().filter(|target| target.is_item());
        let repositories: BTreeSet<&str> = items
            .clone()
            .map(|target| target.repository.as_str())
            .chain([record])
            .collect();
        for repository in &repositories {
            self.ensure(repository)?;
        }
        let mut found: BTreeSet<(&str, usize)> = BTreeSet::new();
        let mut unknown = MilestonesUnknown::default();
        let mut closed = 0;
        for &repository in &repositories {
            let roadmap = &self.read[repository];
            let named = match key {
                Some(key) => roadmap.by_work.get(&key),
                None => roadmap.by_name.get(id),
            };
            found.extend(named.into_iter().flatten().map(|at| (repository, *at)));
            unknown.not_read.extend(roadmap.not_read.iter().cloned());
            closed += usize::from(roadmap.is_closed);
        }
        for target in items {
            let repository = target.repository.as_str();
            let counting = self.read[repository].by_item.get(&target.item);
            found.extend(counting.into_iter().flatten().map(|at| (repository, *at)));
        }
        unknown.closed_repositories = Some(closed).filter(|count| *count > 0);
        Ok(Membership {
            milestones: found
                .into_iter()
                .map(|(repository, at)| self.read[repository].milestones[at].clone())
                .collect(),
            milestones_unknown: Some(unknown).filter(|held| *held != MilestonesUnknown::default()),
        })
    }

    /// The milestones of the work `found`.
    ///
    /// # Errors
    /// The database cannot be used.
    pub(crate) fn of(&mut self, found: &Found) -> Result<Membership, CliError> {
        let targets: Vec<ItemRef> = found
            .work
            .opening()
            .into_iter()
            .flat_map(|(_, opening)| &opening.targets)
            .map(|target| ItemRef::parse(target, &found.repository))
            .collect();
        let mut membership = self.judge(&found.repository, Some(found.key), &found.id, &targets)?;
        if found.hidden {
            let unknown = membership.milestones_unknown.get_or_insert_default();
            unknown.not_read.push(Unread {
                name: found.id.clone(),
                reason: "the work is private, and you may not read what it is about".to_string(),
            });
        }
        Ok(membership)
    }

    /// The repositories of `targets` that ask of a work of their items which milestone it belongs to.
    pub(crate) fn requiring(&self, targets: &[ItemRef]) -> BTreeSet<String> {
        targets
            .iter()
            .filter(|target| target.is_item())
            .filter(|target| {
                self.read
                    .get(&target.repository)
                    .is_some_and(|roadmap| roadmap.require)
            })
            .map(|target| target.repository.clone())
            .collect()
    }
}
