//! The merged pull requests a canon server was told of, and the open works they belong to (`docs/design/020-plan-graph.md`,
//! "Holding and handing over"). A merge is noted once ([`note`]). Which works it belongs to is computed when a work is read,
//! from what was noted and from the events and the draft of the work: no file is read and no git is run for it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

use canon_model::work_event::WorkState;
use canon_model::works_place::MergedPull;
use regex::Regex;
use rusqlite::{Connection, params};

use super::compare::ItemRef;
use super::db::DbError;
use super::find::{self, Found};
use super::place::{Place, db_error};
use super::report::{Draft, MergeNoted, ReconcileHint, Via};
use super::{note, view};
use crate::brief_parts::without_references;
use crate::cli_error::CliError;
use crate::links::PullRequestRef;

/// A pull request as a text names it: its address, or `<owner>/<name>#<number>`.
static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:https://github\.com/([A-Za-z0-9._-]+/[A-Za-z0-9._-]+)/(?:pull|issues)/|(?:^|[^A-Za-z0-9._/-])([A-Za-z0-9._-]+/[A-Za-z0-9._-]+)#)([1-9][0-9]*)")
        .expect("the pattern of a pull request compiles")
});

/// The change `target` of a work names, with its repository where it says one: `change:<slug>`, or an item of a source
/// `changes`.
pub(crate) fn change_of_target(target: &str) -> Option<(Option<&str>, &str)> {
    if let Some(slug) = target.strip_prefix("change:") {
        return Some((None, slug));
    }
    let (head, slug) = target.split_once('#')?;
    let (repository, source) = head
        .rsplit_once(':')
        .map_or((None, head), |(repository, source)| {
            (Some(repository), source)
        });
    (source == "changes").then_some((repository, slug))
}

struct Merge {
    repository: String,
    number: u64,
    rev: String,
    /// The merged branch, when it is one of the repository itself.
    branch: Option<String>,
    heard_at: String,
    /// The changes that had it linked when it was heard, as `<owner>/<name>:<slug>`.
    changes: Vec<String>,
}

/// The merges that were noted, by what a work can name them by. Names of repositories are compared without case.
#[derive(Default)]
pub(crate) struct Merges {
    /// The first heard first.
    all: Vec<Merge>,
    numbers: HashMap<(String, u64), usize>,
    branches: HashMap<(String, String), Vec<usize>>,
    changes: HashMap<(String, String), Vec<usize>>,
}

/// Every merge that was noted.
pub(crate) fn noted(conn: &Connection) -> Result<Merges, DbError> {
    let mut all = conn.prepare_cached("SELECT repository, number, rev, branch, heard_at, changes FROM merged_pull ORDER BY heard_at, repository, number")?;
    let all = all.query_map([], |row| {
        let changes: String = row.get(5)?;
        Ok(Merge {
            repository: row.get(0)?,
            number: row.get(1)?,
            rev: row.get(2)?,
            branch: row.get(3)?,
            heard_at: row.get(4)?,
            changes: serde_json::from_str(&changes).unwrap_or_default(),
        })
    })?;
    Ok(Merges::of_all(all.collect::<Result<_, _>>()?))
}

/// The last draft of each open work that has one, by its repository and its id, in one question.
pub(crate) fn drafts(conn: &Connection) -> Result<HashMap<(String, String), Draft>, DbError> {
    let mut drafts = conn.prepare_cached(
        "SELECT draft.repository, draft.work, draft.actor, draft.number, draft.at, draft.body
         FROM work JOIN repository ON repository.id = work.repository
         JOIN draft ON draft.repository = repository.name AND draft.work = work.id
         WHERE work.state = 'open'
           AND draft.number = (SELECT MAX(last.number) FROM draft AS last WHERE last.repository = draft.repository AND last.work = draft.work)",
    )?;
    let drafts = drafts.query_map([], |row| {
        Ok((
            (row.get(0)?, row.get(1)?),
            Draft {
                by: row.get(2)?,
                number: row.get(3)?,
                at: row.get(4)?,
                text: row.get(5)?,
            },
        ))
    })?;
    Ok(drafts.collect::<Result<_, _>>()?)
}

/// What a list needs to say of each of its works: the merges and the last drafts, each read once.
pub(crate) struct Hints {
    merges: Merges,
    drafts: HashMap<(String, String), Draft>,
}

impl Hints {
    pub(crate) fn new(conn: &Connection) -> Result<Hints, DbError> {
        let merges = noted(conn)?;
        let drafts = if merges.all.is_empty() {
            HashMap::new()
        } else {
            drafts(conn)?
        };
        Ok(Hints { merges, drafts })
    }

    /// [`Merges::of`] the work `found` with its last draft.
    pub(crate) fn of(&self, place: &Place, found: &Found) -> Vec<ReconcileHint> {
        if self.merges.all.is_empty() {
            return Vec::new();
        }
        let key = (found.repository.clone(), found.id.clone());
        self.merges.of(place, found, self.drafts.get(&key))
    }
}

/// When `found`, whose last draft is `draft`, was last saved, and the text of that save: the later of its draft and its
/// brief. A work with neither was last saved when it was opened, with no text.
fn last_save(found: &Found, draft: Option<&Draft>) -> (String, String) {
    // a number from a database put back from a copy can be higher than that of a later hand-over, so the time counts too
    let handed = view::last_brief(found).filter(|(brief, hold)| {
        draft.is_none_or(|draft| {
            hold.is_some_and(|hold| draft.number <= hold) || draft.at < brief.at
        })
    });
    match (handed, draft) {
        (Some((brief, _)), _) => (brief.at, brief.text),
        (None, Some(draft)) => (draft.at.clone(), draft.text.clone()),
        (None, None) => (
            found.work.opened_at().map(view::time).unwrap_or_default(),
            String::new(),
        ),
    }
}

impl Merges {
    fn of_all(all: Vec<Merge>) -> Merges {
        let mut merges = Merges::default();
        for (at, merge) in all.iter().enumerate() {
            let repository = merge.repository.to_ascii_lowercase();
            merges
                .numbers
                .insert((repository.clone(), merge.number), at);
            if let Some(branch) = &merge.branch {
                let held = merges.branches.entry((repository, branch.clone()));
                held.or_default().push(at);
            }
            for change in &merge.changes {
                if let Some((repository, slug)) = change.rsplit_once(':') {
                    let key = (repository.to_ascii_lowercase(), slug.to_string());
                    merges.changes.entry(key).or_default().push(at);
                }
            }
        }
        merges.all = all;
        merges
    }

    /// The merges that belong to the open work `found`, whose last draft is `draft`, and that were heard after it was last
    /// saved, the first heard first. Of a repository the caller may not read none is told, and nothing of a work he may not
    /// read.
    pub(crate) fn of(
        &self,
        place: &Place,
        found: &Found,
        draft: Option<&Draft>,
    ) -> Vec<ReconcileHint> {
        let Some(newest) = self.all.last().map(|merge| merge.heard_at.as_str()) else {
            return Vec::new();
        };
        // times are written alike, so they compare as texts
        if found.hidden
            || found.state() != WorkState::Open
            || draft.is_some_and(|draft| draft.at.as_str() >= newest)
        {
            return Vec::new();
        }
        let brought;
        let draft = match draft {
            Some(draft) => Some(draft),
            None => {
                brought = view::brought(found);
                brought.as_ref()
            }
        };
        let (saved_at, text) = last_save(found, draft);
        if saved_at.as_str() >= newest {
            return Vec::new();
        }
        let mut ways: BTreeMap<usize, BTreeSet<Via>> = BTreeMap::new();
        self.declared(found, &mut ways);
        self.about(found, &mut ways);
        for named in NAMED.captures_iter(&without_references(&text)) {
            let repository = named.get(1).or_else(|| named.get(2));
            if let (Some(repository), Ok(number)) = (repository, named[3].parse())
                && let Some(at) = self
                    .numbers
                    .get(&(repository.as_str().to_ascii_lowercase(), number))
            {
                ways.entry(*at).or_default().insert(Via::Text);
            }
        }
        ways.into_iter()
            .map(|(at, via)| (&self.all[at], via))
            .filter(|(merge, _)| {
                merge.heard_at > saved_at
                    && place.covered.iter().any(|held| {
                        held.readable && held.name.eq_ignore_ascii_case(&merge.repository)
                    })
            })
            .map(|(merge, via)| ReconcileHint {
                pull_request: format!("{}#{}", merge.repository, merge.number),
                rev: merge.rev.clone(),
                heard_at: merge.heard_at.clone(),
                via: via.into_iter().collect(),
            })
            .collect()
    }

    /// Adds the merges of the branches `found` declares: `<owner>/<name>:<branch>` names its repository, a bare name is a
    /// branch of each repository the work is for.
    fn declared(&self, found: &Found, ways: &mut BTreeMap<usize, BTreeSet<Via>>) {
        let own = std::slice::from_ref(&found.repository);
        let for_repositories = found.work.for_repositories().unwrap_or(own);
        for declared in found.work.branches() {
            let (named, branch) = match declared.split_once(':') {
                Some((repository, branch)) => (Some(repository), branch),
                None => (None, declared.as_str()),
            };
            let repositories = named
                .into_iter()
                .chain(for_repositories.iter().map(String::as_str).filter(|_| named.is_none()));
            for repository in repositories {
                let key = (repository.to_ascii_lowercase(), branch.to_string());
                for at in self.branches.get(&key).into_iter().flatten() {
                    ways.entry(*at).or_default().insert(Via::Branch);
                }
            }
        }
    }

    /// Adds the merges of the pull requests `found` is about, and of those linked on a change it is about.
    fn about(&self, found: &Found, ways: &mut BTreeMap<usize, BTreeSet<Via>>) {
        let targets = found.work.opening().into_iter();
        for target in targets.flat_map(|(_, opening)| &opening.targets) {
            if let Some((repository, slug)) = change_of_target(target) {
                let repository = repository.unwrap_or(&found.repository);
                let key = (repository.to_ascii_lowercase(), slug.to_string());
                for at in self.changes.get(&key).into_iter().flatten() {
                    ways.entry(*at).or_default().insert(Via::Change);
                }
            }
            let item = ItemRef::parse(target, &found.repository);
            if item.is_item()
                && let Some(number) = item.item.strip_prefix("issues#")
                && let Ok(number) = number.parse()
                && let Some(at) = self
                    .numbers
                    .get(&(item.repository.to_ascii_lowercase(), number))
            {
                ways.entry(*at).or_default().insert(Via::Target);
            }
        }
    }
}

/// `hints` in words, for a line of a text answer; empty when there is none.
pub(crate) fn said(hints: &[ReconcileHint]) -> String {
    let merges: Vec<String> = hints
        .iter()
        .map(|hint| {
            let via: Vec<&str> = hint
                .via
                .iter()
                .map(|via| match via {
                    Via::Branch => "branch",
                    Via::Target => "target",
                    Via::Change => "change",
                    Via::Text => "text",
                })
                .collect();
            format!(
                "{} as {} ({})",
                hint.pull_request,
                hint.rev,
                via.join(", ")
            )
        })
        .collect();
    merges.join("; ")
}

/// The changes the works `works` are about that have the pull request `number` of `place.here` linked now, as
/// `<owner>/<name>:<slug>`.
fn linked_changes(place: &Place, works: &[Found], number: u64) -> Vec<String> {
    let mut about: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for found in works {
        let targets = found.work.opening().into_iter();
        for target in targets.flat_map(|(_, opening)| &opening.targets) {
            if let Some((repository, slug)) = change_of_target(target) {
                let repository = repository.unwrap_or(&found.repository);
                about.entry(repository).or_default().insert(slug);
            }
        }
    }
    let asked = PullRequestRef {
        repository: Some(place.here.clone()),
        number,
    };
    let mut linked = Vec::new();
    for (repository, slugs) in about {
        let folder = if repository == place.here {
            Some(place.repo.as_path())
        } else {
            place.repo_path(repository)
        };
        // a repository whose links do not read has none to tell of
        let Some(found) =
            folder.and_then(|folder| crate::links::for_pull_request(folder, &asked, &[]).ok())
        else {
            continue;
        };
        for change in found.changes {
            if slugs.contains(change.as_str()) {
                linked.push(format!("{repository}:{}", change.as_str()));
            }
        }
    }
    linked
}

/// Notes the merge `merged` of a pull request of `place.here` and says which open works it belongs to; `None` for one that
/// was noted before, of which nothing changes. The works it belongs to are told to the server as changed.
pub(crate) fn note(place: &Place, merged: &MergedPull) -> Result<Option<MergeNoted>, CliError> {
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let conn = place.db.conn();
    let transaction = place.db.write_as_read()?;
    let keys: Vec<i64> = conn
        .prepare("SELECT key FROM work WHERE state = 'open' ORDER BY key")
        .and_then(|mut open| open.query_map([], |row| row.get(0))?.collect())
        .map_err(sql)?;
    let works: Vec<Found> = keys
        .into_iter()
        .map(|key| find::load(place, key))
        .collect::<Result<_, _>>()?;
    let merge = Merge {
        repository: place.here.clone(),
        number: merged.number,
        rev: merged.rev.clone(),
        branch: merged.branch.clone(),
        heard_at: view::time(merged.heard_at),
        changes: linked_changes(place, &works, merged.number),
    };
    let changes = serde_json::Value::from(merge.changes.as_slice()).to_string();
    let inserted = conn
        .execute(
            "INSERT OR IGNORE INTO merged_pull (repository, number, rev, branch, heard_at, changes) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![merge.repository, merge.number, merge.rev, merge.branch, merge.heard_at, changes],
        )
        .map_err(sql)?;
    if inserted == 0 {
        return Ok(None);
    }
    let merges = Merges::of_all(vec![merge]);
    let drafts = drafts(conn)?;
    let mut noted = MergeNoted {
        count: 0,
        works: Vec::new(),
    };
    for found in &works {
        let draft = drafts.get(&(found.repository.clone(), found.id.clone()));
        if merges.of(place, found, draft).is_empty() {
            continue;
        }
        note::held_or_drafted(&found.repository, &found.id);
        noted.count += 1;
        if !found.private {
            noted
                .works
                .push(format!("{}:{}", found.repository, found.id));
        }
    }
    transaction.commit().map_err(sql)?;
    Ok(Some(noted))
}
