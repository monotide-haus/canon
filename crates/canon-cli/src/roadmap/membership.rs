//! Which milestones a work belongs to (0.68 F5). Nobody writes it down: a milestone names the work in `links.works` or
//! `links.chains`, or counts an item the work is about. It counts what its state counts ([`super::count`]) and the scenarios
//! below that.
//!
//! The roadmaps asked are those of the repositories of the work's items and that of the repository that records the work. The
//! run reads that of its own repository from the files, once. Of another repository it has none of them, so whoever brings a
//! repository up to date notes what its roadmap says ([`bring`]).
//!
//! `none` is said only when all of that was read and nothing applies.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use canon_model::files::canon_yaml::RoadmapWorks;
use rusqlite::{OptionalExtension as _, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::count::{Tree, Unread, count};
use super::{load_effective_roadmap_section, milestones};
use crate::cli_error::{CliError, failed, refused};
use crate::items::{Fate, Lines, scenarios};
use crate::works::compare::ItemRef;
use crate::works::db::DbError;
use crate::works::find::{self, Found};
use crate::works::items::Items;
use crate::works::notices;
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
    /// Whether it is one of those `--milestone` asks for.
    pub(crate) fn is_of(&self, wanted: &Wanted) -> bool {
        match wanted {
            Wanted::None => *self == Membership::default(),
            Wanted::Unknown => self.milestones_unknown.is_some(),
            Wanted::Of { repository, id } => self
                .milestones
                .iter()
                .any(|held| held.repository == *repository && held.id == *id),
        }
    }

    /// The line of the text of a work; `None` when there is nothing to say.
    pub(crate) fn text(&self, here: &str) -> Option<String> {
        let mut said: Vec<String> = self
            .milestones
            .iter()
            .map(|held| {
                if held.repository == here {
                    format!("{} ({})", held.id, held.title)
                } else {
                    format!("{}:{} ({})", held.repository, held.id, held.title)
                }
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
    /// Every name of every item and scenario of this repository it counts.
    items: BTreeSet<String>,
    /// The items of other repositories it names, as it writes them. A work about exactly one of them is its work: what lies
    /// below such an item and what it is called since are in that repository, and are not looked at.
    elsewhere: Vec<String>,
}

/// What the roadmap of the repository of `place` says of its `items`. `left_out` are the sources of items that do not read,
/// each with why. It refuses nothing: what cannot be read is noted.
fn of_files(place: &Place, items: &Items, left_out: &[(String, String)]) -> Noted {
    let (repo, here) = (place.repo.as_path(), place.here.as_str());
    let mut noted = Noted::default();
    let section = match load_effective_roadmap_section(repo) {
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
        // a repository that says nothing of a roadmap and has no file at the usual path has none.
        // a records-only hub repository (`without_code`) with `require_present: false` delegates
        // milestone definitions to covered repositories, so a missing local roadmap file is
        // expected and must not mark milestones unknown (which would suppress `roadmap.works: require`).
        Ok(None) => {
            if let Some(ref cfg) = section
                && (!place.is_without_code() || cfg.require_present)
            {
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
    let none = Lines::default();
    let lines = match notices::lines(place, items) {
        Ok(lines) => lines.unwrap_or(&none),
        Err(error) => {
            noted.unread.push(error.to_string());
            &none
        }
    };
    noted.unread.extend(
        lines
            .unread()
            .iter()
            .map(|(file, why)| format!("the line `{file}` about an item does not read: {why}")),
    );
    noted.unread.extend(
        left_out
            .iter()
            .map(|(source, why)| format!("the source of items `{source}` does not read: {why}")),
    );
    let tree = Tree::of(&items.items, items.has_issue_source());
    let below = scenarios::below(items, lines);
    let is_dropped = |id: &str| lines.dropped(id).is_some() || lines.is_retired(id);
    for milestone in roadmap {
        let links = &milestone.links;
        let mut counted = Vec::new();
        let mut elsewhere = Vec::new();
        for name in &links.items {
            let item = ItemRef::parse(name, here);
            // as for its state, a milestone walks the items of its own repository alone
            if item.repository != here {
                elsewhere.push(name.clone());
                continue;
            }
            if matches!(lines.fate(&item.item), Fate::Unknown) {
                noted.unread.push(format!(
                    "`{name}`: the lines about it lead back to where they began"
                ));
            }
            counted.extend(count(&item.item, &tree, lines, &is_dropped).0);
        }
        let mut names = BTreeSet::new();
        for id in &counted {
            let became = lines.became(id).into_iter().map(|(from, _)| from);
            for name in lines.names(id).into_iter().chain(became) {
                names.insert(name.to_string());
                let row = items.rows.get(name);
                // a retired or superseded scenario that an entry lists is not put below it, and counts here all the same
                let listed = row.into_iter().flat_map(|row| &row.closed_listed);
                let mut under: Vec<&str> = below
                    .get(name)
                    .into_iter()
                    .flatten()
                    .chain(listed)
                    .map(String::as_str)
                    .collect();
                // apart from `names`: a scenario the milestone also names itself has successors all the same
                let mut walked = BTreeSet::new();
                while let Some(scenario) = under.pop() {
                    if !walked.insert(scenario) {
                        continue;
                    }
                    names.insert(scenario.to_string());
                    // what superseded a scenario of an entry stands in its place
                    if row.is_some() {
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
            elsewhere,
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
    Ok(of_files(place, items, &left_out))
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
    crate::works::note::roadmap();
    Ok(())
}

/// The roadmap of a repository, as a run asks it.
#[derive(Default)]
struct Roadmap {
    require: bool,
    milestones: Vec<WorkMilestone>,
    /// The places in `milestones` of those that count an item of the repository.
    by_item: HashMap<String, Vec<usize>>,
    /// Of those that name an item of another one.
    elsewhere: HashMap<ItemRef, Vec<usize>>,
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

    fn of(
        place: &Place,
        names: &mut find::Names,
        repository: &str,
        noted: Noted,
    ) -> Result<Roadmap, CliError> {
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
            for item in milestone.elsewhere {
                let item = ItemRef::parse(&item, repository);
                roadmap.elsewhere.entry(item).or_default().push(at);
            }
            for name in milestone.works {
                match names.row(place, repository, &name)? {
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

/// What `works list --milestone` asks for.
pub(crate) enum Wanted {
    /// The works of no milestone.
    None,
    /// The works nobody can say it of.
    Unknown,
    Of {
        repository: String,
        id: String,
    },
}

/// Splits a milestone reference (`<id>` or `<owner/name>:<id>`) into `(repository, id)`.
pub(crate) fn parse_milestone_ref<'a>(raw: &'a str, default_repo: &'a str) -> (&'a str, &'a str) {
    raw.rsplit_once(':').unwrap_or((default_repo, raw))
}

/// Real repository names in `for_repositories`, excluding empty entries and the literal sentinel `none`.
fn real_for_repositories(for_repositories: &[String]) -> impl Iterator<Item = &str> {
    for_repositories
        .iter()
        .map(String::as_str)
        .filter(|repo| !repo.is_empty() && !repo.eq_ignore_ascii_case("none"))
}

/// The default roadmap repository for a work recorded in `record` for `for_repositories`: when the work is for a single
/// real repository, bare `<id>` milestone references resolve against that repository; otherwise against `record`.
pub(crate) fn default_roadmap_repo<'a>(record: &'a str, for_repositories: &'a [String]) -> &'a str {
    let mut real = real_for_repositories(for_repositories);
    match (real.next(), real.next()) {
        (Some(one), None) => one,
        _ => record,
    }
}

/// Formats explicit milestone references so cross-repository bindings always carry `<owner/name>:<id>`.
pub(crate) fn canonical_milestone_refs(
    record: &str,
    default_repo: &str,
    direct: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    for raw in direct {
        let (repo, id) = parse_milestone_ref(raw, default_repo);
        let formatted = if repo == record {
            id.to_string()
        } else {
            format!("{repo}:{id}")
        };
        if !out.contains(&formatted) {
            out.push(formatted);
        }
    }
    out
}

/// The roadmaps one run asks, each read once.
pub(crate) struct Roadmaps<'p> {
    place: &'p Place,
    read: BTreeMap<String, Roadmap>,
    names: find::Names,
}

impl<'p> Roadmaps<'p> {
    pub(crate) fn new(place: &'p Place) -> Roadmaps<'p> {
        Roadmaps {
            place,
            read: BTreeMap::new(),
            names: find::Names::default(),
        }
    }

    fn roadmap(&mut self, repository: &str) -> Result<Roadmap, CliError> {
        let place = self.place;
        let covered = place.covered.iter().find(|held| held.name == repository);
        let covered = match covered {
            Some(covered) if covered.readable => covered,
            // one that is not there is not told from one that may not be read
            _ if place.served => {
                return Ok(Roadmap {
                    is_closed: true,
                    ..Roadmap::default()
                });
            }
            _ => {
                return Ok(Roadmap::not_read(
                    repository,
                    "no canon server says what that repository holds",
                ));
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
                    ));
                }
            }
        };
        Roadmap::of(place, &mut self.names, repository, noted)
    }

    /// Reads `--milestone <wanted>`: `none`, `unknown`, the id of a milestone of this repository, or
    /// `<owner/name>:<id>` for one of another.
    ///
    /// # Errors
    /// The roadmap it names has no such milestone, or was not read.
    pub(crate) fn wanted(&mut self, wanted: &str) -> Result<Wanted, CliError> {
        match wanted {
            NONE => return Ok(Wanted::None),
            UNKNOWN => return Ok(Wanted::Unknown),
            _ => {}
        }
        let place = self.place;
        let (repository, id) = wanted
            .rsplit_once(':')
            .unwrap_or((place.here.as_str(), wanted));
        self.ensure(repository)?;
        let roadmap = &self.read[repository];
        if roadmap.milestones.iter().any(|held| held.id == id) {
            return Ok(Wanted::Of {
                repository: repository.to_string(),
                id: id.to_string(),
            });
        }
        // of a roadmap that gave no milestone and did not read, nobody can say that it has not this one
        if roadmap.is_closed || (roadmap.milestones.is_empty() && !roadmap.not_read.is_empty()) {
            let why: Vec<&str> = roadmap
                .not_read
                .iter()
                .map(|out| out.reason.as_str())
                .collect();
            let why = match why.as_slice() {
                [] => String::new(),
                why => format!(": {}", why.join("; ")),
            };
            return Err(refused(
                "ROADMAP_UNAVAILABLE",
                format!("the roadmap of `{repository}` was not read, so nobody can say which works are of its milestone `{id}`{why}"),
            )
            .field("/milestone")
            .hint(atip::Hint::text(
                "run the same command again once the roadmap can be read; `--milestone unknown` shows the works nobody can say it of",
            )));
        }
        Err(refused(
            "MILESTONE_NOT_FOUND",
            format!("there is no milestone `{id}` in the roadmap of `{repository}`"),
        )
        .field("/milestone")
        .hint(atip::Hint::text(
            "`canon milestones list` shows the milestones of a repository; name one of another as `<owner/name>:<id>`",
        )))
    }

    /// The repositories whose roadmaps were asked.
    pub(crate) fn asked(&self) -> impl Iterator<Item = &String> {
        self.read.keys()
    }

    fn ensure(&mut self, repository: &str) -> Result<(), CliError> {
        if !self.read.contains_key(repository) {
            let roadmap = self.roadmap(repository)?;
            self.read.insert(repository.to_string(), roadmap);
        }
        Ok(())
    }

    /// Validates explicit `--milestone` bindings (`<id>` or `<owner/name>:<id>`) against their target roadmaps.
    ///
    /// # Errors
    /// Refuses with `MILESTONE_NOT_FOUND` (field `/milestone`) when a named milestone does not exist or when the
    /// explicitly named target roadmap is missing or unreadable.
    pub(crate) fn validate_direct(
        &mut self,
        record: &str,
        direct: &[String],
    ) -> Result<Vec<WorkMilestone>, CliError> {
        let mut resolved = Vec::with_capacity(direct.len());
        for raw in direct {
            let (repository, id) = parse_milestone_ref(raw, record);
            if repository.is_empty() || id.is_empty() {
                return Err(refused(
                    "MILESTONE_NOT_FOUND",
                    format!("`{raw}` is not a valid milestone reference"),
                )
                .field("/milestone")
                .hint(atip::Hint::text(
                    "`canon milestones list` shows the milestones of a repository; name one of another as `<owner/name>:<id>`",
                )));
            }
            self.ensure(repository)?;
            let roadmap = &self.read[repository];
            if let Some(found) = roadmap.milestones.iter().find(|held| held.id == id) {
                resolved.push(found.clone());
                continue;
            }
            let message = if roadmap.is_closed
                || (roadmap.milestones.is_empty() && !roadmap.not_read.is_empty())
            {
                let why: Vec<&str> = roadmap
                    .not_read
                    .iter()
                    .map(|out| out.reason.as_str())
                    .collect();
                match why.as_slice() {
                    [] => format!(
                        "cannot bind milestone `{id}`: the roadmap of `{repository}` is missing or unreadable"
                    ),
                    why => format!(
                        "cannot bind milestone `{id}`: the roadmap of `{repository}` is missing or unreadable ({})",
                        why.join("; ")
                    ),
                }
            } else {
                format!("there is no milestone `{id}` in the roadmap of `{repository}`")
            };
            return Err(refused("MILESTONE_NOT_FOUND", message)
                .field("/milestone")
                .hint(atip::Hint::text(
                    "`canon milestones list` shows the milestones of a repository; name one of another as `<owner/name>:<id>`",
                )));
        }
        Ok(resolved)
    }

    /// The milestones of a work recorded in `record` that is about `targets` and `for_repositories`, unioned with direct
    /// milestone bindings (`<id>` or `<owner/name>:<id>`). `key` is the row of one that is there; one that is being opened is
    /// named by `id` alone.
    ///
    /// # Errors
    /// The database cannot be used.
    pub(crate) fn judge_with_direct(
        &mut self,
        record: &str,
        key: Option<i64>,
        id: &str,
        targets: &[ItemRef],
        for_repositories: &[String],
        direct: &[String],
    ) -> Result<Membership, CliError> {
        let items = targets.iter().filter(|target| target.is_item());
        let default_repo = default_roadmap_repo(record, for_repositories);
        let direct_repos = direct
            .iter()
            .map(|raw| parse_milestone_ref(raw, default_repo).0)
            .filter(|repo| !repo.is_empty());
        let repositories: BTreeSet<&str> = items
            .clone()
            .map(|target| target.repository.as_str())
            .chain(real_for_repositories(for_repositories))
            .chain(direct_repos)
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
            for target in items.clone() {
                let counting = if target.repository == repository {
                    roadmap.by_item.get(&target.item)
                } else {
                    roadmap.elsewhere.get(target)
                };
                found.extend(counting.into_iter().flatten().map(|at| (repository, *at)));
            }
            unknown.not_read.extend(roadmap.not_read.iter().cloned());
            closed += usize::from(roadmap.is_closed);
        }
        for raw in direct {
            let (repository, mid) = parse_milestone_ref(raw, default_repo);
            if let Some(roadmap) = self.read.get(repository)
                && let Some(at) = roadmap.milestones.iter().position(|held| held.id == mid)
            {
                found.insert((repository, at));
            }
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
        let opening = found.work.opening().map(|(_, opening)| opening);
        let targets: Vec<ItemRef> = opening
            .into_iter()
            .flat_map(|opening| &opening.targets)
            .map(|target| ItemRef::parse(target, &found.repository))
            .collect();
        let for_repositories = found.work.for_repositories().unwrap_or(&[]);
        let direct = found.work.direct_milestones();
        let mut membership = self.judge_with_direct(
            &found.repository,
            Some(found.key),
            &found.id,
            &targets,
            for_repositories,
            direct,
        )?;
        if found.hidden {
            let unknown = membership.milestones_unknown.get_or_insert_default();
            unknown.not_read.push(Unread {
                name: found.id.clone(),
                reason: "the work is private, and you may not read what it is about".to_string(),
            });
        }
        Ok(membership)
    }

    /// The repositories of `targets`, `for_repositories`, and the current repository that ask of a work which milestone it belongs to.
    pub(crate) fn requiring(
        &self,
        targets: &[ItemRef],
        for_repositories: &[String],
    ) -> BTreeSet<String> {
        targets
            .iter()
            .filter(|target| target.is_item())
            .map(|target| target.repository.as_str())
            .chain(real_for_repositories(for_repositories))
            .chain(std::iter::once(self.place.here.as_str()))
            .filter(|repository| {
                self.read
                    .get(*repository)
                    .is_some_and(|roadmap| roadmap.require)
            })
            .map(ToString::to_string)
            .collect()
    }
}
