//! `canon works search`: what there is, in every repository the caller may read.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use canon_model::work_event::NotCompared;
use rusqlite::params;

use super::compare::{not_compared, target, ItemRef, Target};
use super::db::DbError;
use super::find;
use super::place::{reader, Place};
use super::report::{RepositoryAnswer, WordAnswer, WorkSearchReport};
use super::view;
use crate::cli::works::WorkSearchArgs;
use crate::cli_error::{refused, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

/// A work that was found.
#[derive(Debug, Default)]
struct Hit {
    /// It is the current result of the item.
    current: bool,
    /// How many of the words it has.
    words: usize,
    opened_at: Option<String>,
}

/// One row the database found: the work, its repository, whether it is private, and when it was opened.
type Row = (i64, String, bool, Option<String>);

const FOUND: &str = "SELECT work.key, repository.name, work.private, work.opened_at FROM work JOIN repository ON repository.id = work.repository";

/// The works `sql` finds that the caller may read.
fn works(place: &Place, sql: &str, values: impl rusqlite::Params) -> Result<Vec<Row>, DbError> {
    let rows = place
        .db
        .conn()
        .prepare_cached(sql)?
        .query_map(values, |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<Result<Vec<Row>, _>>()?;
    Ok(rows
        .into_iter()
        .filter(|(_, repository, private, _)| {
            place
                .covered
                .iter()
                .any(|held| held.readable && held.name == *repository)
                && (!private || place.may_write(repository))
        })
        .collect())
}

/// The works that have `word`.
fn with_word(place: &Place, word: &str) -> Result<Vec<Row>, DbError> {
    // the index holds three characters and more
    if word.chars().count() >= 3 {
        let quoted = format!("\"{}\"", word.replace('"', "\"\""));
        let sql = format!("{FOUND} JOIN fts ON fts.rowid = work.key WHERE fts MATCH ?1");
        return works(place, &sql, [quoted]);
    }
    let sql = format!("{FOUND} JOIN fts ON fts.rowid = work.key WHERE instr(lower(fts.title || char(10) || fts.body), ?1) > 0");
    works(place, &sql, [word.to_lowercase()])
}

/// What is wrong with a repository: why it was not read at all, or how much of it does not read.
fn trouble(out: &[NotCompared]) -> (bool, Option<String>) {
    if let Some(whole) = out
        .iter()
        .find(|part| part.source.is_none() && part.work.is_none())
    {
        return (true, Some(whole.reason.clone()));
    }
    let works = out.iter().filter(|part| part.work.is_some()).count();
    (
        false,
        (works > 0).then(|| format!("{works} of its works do not read")),
    )
}

fn search(args: &WorkSearchArgs) -> Result<WorkSearchReport, CliError> {
    let place = Place::enter(&resolve_repo_root(&args.repo), reader().as_ref())?;
    let mut hits: BTreeMap<i64, Hit> = BTreeMap::new();
    if let Some(given) = &args.item {
        let item = ItemRef::parse(given, &place.here);
        let readable = place
            .covered
            .iter()
            .any(|held| held.readable && held.name == item.repository);
        if !readable || target(place.db.conn(), &item)? == Target::None {
            return Err(
                refused("ITEM_NOT_FOUND", format!("there is no item `{given}`"))
                    .field("/item")
                    .hint(atip::Hint::text(
                        "`canon items list` shows the items there are",
                    )),
            );
        }
        let sql = format!("{FOUND} JOIN target ON target.work = work.key WHERE target.repository = ?1 AND target.item = ?2");
        for (key, _, _, opened_at) in works(&place, &sql, params![item.repository, item.item])? {
            let hit = hits.entry(key).or_default();
            hit.current = view::is_current(&place, key)?;
            hit.opened_at = opened_at;
        }
    }

    let mut troubles = Vec::new();
    for held in place.covered.iter().filter(|held| held.readable) {
        let out = not_compared(place.db.conn(), held)?;
        troubles.push((held.name.clone(), trouble(&out)));
    }
    let mut asked: Vec<&String> = Vec::new();
    for word in &args.words {
        if !asked.contains(&word) {
            asked.push(word);
        }
    }
    let mut words = Vec::with_capacity(asked.len());
    for word in asked {
        let mut counts: BTreeMap<String, u32> = BTreeMap::new();
        for (key, repository, _, opened_at) in with_word(&place, word)? {
            *counts.entry(repository).or_default() += 1;
            let hit = hits.entry(key).or_default();
            hit.words += 1;
            hit.opened_at = opened_at;
        }
        let repositories = troubles
            .iter()
            .map(|(name, (whole, why))| RepositoryAnswer {
                repository: name.clone(),
                works: (!whole).then(|| counts.get(name).copied().unwrap_or(0)),
                not_read: why.clone(),
            })
            .collect();
        words.push(WordAnswer {
            word: word.clone(),
            repositories,
        });
    }

    let mut order: Vec<(i64, Hit)> = hits.into_iter().collect();
    order.sort_by(|(a, one), (b, two)| {
        let rank = |key: i64, hit: &Hit| (Reverse(hit.current), Reverse(hit.words), Reverse(key));
        let ((first, words, key), (first2, words2, key2)) = (rank(*a, one), rank(*b, two));
        (first, words, Reverse(&one.opened_at), key).cmp(&(
            first2,
            words2,
            Reverse(&two.opened_at),
            key2,
        ))
    });
    let limit = args.limit.map_or(usize::MAX, |limit| {
        usize::try_from(limit).unwrap_or(usize::MAX)
    });
    let count = |count: usize| (count > 0).then_some(count);
    let more = count(order.len().saturating_sub(limit));
    let works = order
        .iter()
        .take(limit)
        .map(|(key, _)| view::line(&place, &find::load(&place, *key)?))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(WorkSearchReport {
        words,
        works,
        more,
        closed_repositories: count(place.covered.iter().filter(|held| !held.readable).count()),
    })
}

fn say(report: &WorkSearchReport) {
    for word in &report.words {
        crate::say!(false, "{}:", word.word);
        for held in &word.repositories {
            let works = match held.works {
                Some(0) => Some("none".to_string()),
                Some(1) => Some("1 work".to_string()),
                Some(works) => Some(format!("{works} works")),
                None => None,
            };
            let not_read = held.not_read.as_ref().map(|why| match held.works {
                Some(_) => why.clone(),
                None => format!("not read: {why}"),
            });
            let said: Vec<String> = [works, not_read].into_iter().flatten().collect();
            crate::say!(false, "  {}: {}", held.repository, said.join("; "));
        }
    }
    if let Some(closed) = report.closed_repositories {
        crate::say!(false, "{closed} repositories you may not read");
    }
    for work in &report.works {
        crate::say!(
            false,
            "{}. Open it: `canon works get {}`",
            view::text(work),
            work.id
        );
    }
    if report.works.is_empty() {
        crate::say!(false, "no work was found");
    }
    if let Some(more) = report.more {
        crate::say!(false, "{more} more: a larger `--limit` shows them");
    }
}

pub(crate) fn run(args: &WorkSearchArgs) -> u8 {
    match search(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("works search", &report);
            } else {
                say(&report);
            }
            0
        }
        Err(e) => e.emit("canon works search", args.json),
    }
}
