//! The state of an item, computed from the works about it and their results. Nobody writes it down.
//!
//! | state | when |
//! |---|---|
//! | `in_work` | an open work is about it |
//! | `built` | else, a closed work about it built something or wrote it: a build, a fix or a documentation that delivered its `code` or `text` |
//! | `open` | else |

use std::collections::HashMap;
use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::paths;
use canon_model::work_event::NotCompared;
use schemars::JsonSchema;
use serde::Serialize;

use super::db::DbError;
use super::items::{Items, LeftOut};
use super::place::Place;
use crate::cli_error::CliError;

/// The state of an item.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, JsonSchema, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum ItemState {
    #[default]
    Open,
    InWork,
    Built,
}

impl ItemState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            ItemState::Open => "open",
            ItemState::InWork => "in_work",
            ItemState::Built => "built",
        }
    }
}

/// What every list of items says of their states, once.
pub(crate) const SAID: &str =
    "a state is what the works say: an item built before canon knew works reads as open";

/// The states of the items of a repository.
#[derive(Debug, Default)]
pub(crate) struct States {
    /// Of the items that are not open, by id.
    pub(crate) by_item: HashMap<String, ItemState>,
    /// The repositories the caller may read, and in them the folders of works, that were not read, so that no state says
    /// anything of them.
    pub(crate) not_compared: Vec<NotCompared>,
}

/// The states of the items of the repository at `repo`. A repository without a server that has no work gets no database for
/// this.
pub(crate) fn states(repo: &Path, items: &Items, left_out: &[LeftOut]) -> Result<States, CliError> {
    let works = repo
        .join(paths::LEDGER_DIR)
        .join(format!("kind={}", RecordKind::WorkEvent.as_str()));
    if !super::place::is_told() && !works.exists() {
        return Ok(States::default());
    }
    let place = Place::with_items(repo, items, left_out)?;
    let mut not_compared = Vec::new();
    for held in place.covered.iter().filter(|held| held.readable) {
        let out = super::compare::not_compared(place.db.conn(), held)?;
        // a source of items that does not read is no work
        not_compared.extend(out.into_iter().filter(|part| part.source.is_none()));
    }
    Ok(States {
        by_item: by_item(&place)?,
        not_compared,
    })
}

/// The works of every repository the caller may read count, private ones too.
fn by_item(place: &Place) -> Result<HashMap<String, ItemState>, DbError> {
    let mut found = place.db.conn().prepare_cached(
        "SELECT target.item, repository.name, work.state = 'open' FROM target JOIN work ON work.key = target.work JOIN repository ON repository.id = work.repository
         WHERE target.repository = ?1 AND (work.state = 'open' OR (work.state = 'closed' AND work.kind IN ('build', 'fix', 'documentation')
           AND EXISTS (SELECT 1 FROM result WHERE result.work = work.key AND result.row IN ('code', 'text') AND result.place <> 'passed_to')))",
    )?;
    let found = found.query_map([&place.here], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, bool>(2)?,
        ))
    })?;
    let mut states = HashMap::new();
    for row in found {
        let (item, repository, is_open) = row?;
        let is_readable = place
            .covered
            .iter()
            .any(|held| held.readable && held.name == repository);
        if !is_readable {
            continue;
        }
        let state = states.entry(item).or_insert(ItemState::Built);
        if is_open {
            *state = ItemState::InWork;
        }
    }
    Ok(states)
}
