//! The items of a repository: what a work can be about. An item is read from the file that holds it, and nobody keeps a list
//! of items beside those files.
//!
//! | source | an item is | above it |
//! |---|---|---|
//! | `headings` of `items.sources` | a `#` heading that ends in one `{#name}` | the nearest heading around it that is an item |
//! | `json` of `items.sources` | an entry of a list | the entry or item its `parent` member names |
//! | `json` with a `*` in `list` | an entry of the list inside each row of a list | that row's item, when the rows are a source |
//! | [`SCENARIOS`] | a scenario of a spec root, `scenario#<root>/<id>` | the sections the brief of its flow step links |
//! | [`STANDING`] | a standing subject of every repository | nothing |
//!
//! An item is `<source>#<name>`, and with `ids: file` `<source>#<path>/<name>`. An id is on one item: the second one is refused
//! with both places. A source that cannot be read as it is configured is refused with the file and the place, so that no item
//! is missing without a word.
//!
//! What a `json` source says it has retired ([`Items::retired`]) is no item.

mod entries;
mod files;
mod linked;
mod list;
mod load;
mod reading;
mod retired;
mod scenarios;

use super::item_state;
pub use super::item_state::{ItemState, design};
use std::collections::{BTreeMap, HashMap};

use canon_model::work_event::NotCompared;
use schemars::JsonSchema;
use serde::Serialize;

use self::design::DesignProgress;
use super::item_state::{Ground, Judged, Ref, RowEvidence};
use crate::cli_error::{CliError, refused};
use crate::json_out::Report;

pub(crate) use list::{run_list, unlisted_scenarios};

/// The source of the scenarios.
pub(crate) const SCENARIOS: &str = "scenario";
/// The source of the standing subjects.
pub(crate) const STANDING: &str = "standing";

/// The standing subjects every repository has: what a survey or a cleanup is about.
pub(crate) const SUBJECTS: [(&str, &str); 10] = [
    ("branches", "Branches"),
    ("issues", "Issues"),
    ("design-docs", "Design documents"),
    ("features", "Features"),
    ("tests", "Tests"),
    ("releases", "Releases"),
    ("records", "Records"),
    ("search", "Search"),
    ("budget", "Budget"),
    ("capacity", "Capacity"),
];

/// One item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// `<source>#<item>`.
    pub id: String,
    pub source: String,
    pub title: String,
    /// The items right above it.
    pub above: Vec<String>,
    /// The file that holds it, from the repository's root; absent for a standing subject.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The line of its heading, from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// Its place inside a JSON file, as a JSON pointer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
}

impl Item {
    fn place(&self) -> String {
        match (&self.path, self.line, &self.pointer) {
            (Some(path), Some(line), _) => format!("{path}:{line}"),
            (Some(path), None, Some(pointer)) => format!("{path} {pointer}"),
            (Some(path), None, None) => path.clone(),
            (None, ..) => format!("the source `{}`", self.source),
        }
    }
}

/// What a source reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SourceKind {
    Headings,
    Json,
    Scenarios,
    Standing,
}

/// One source and how much it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub kind: SourceKind,
    /// How many items it holds, whatever this answer lists of them.
    pub items: usize,
    /// How many headings carry no id and are no items; for a source of headings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headings_without_id: Option<usize>,
    /// How many ids it has retired, which are no items; for a source with `retired`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retired: Option<usize>,
}

/// One item of an `items list` report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListedItem {
    #[serde(flatten)]
    pub item: Item,
    /// The first that fits: `dropped`, `note` (nothing to build), `in_work`, `built`, `deferred`, else `open`.
    pub state: ItemState,
    /// What the state stands on: works, scenarios, rows of surveys and lines about the item.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub grounds: Vec<Ground>,
    /// The works about it and the scenarios below it that nobody has looked at since its meaning changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_looked_at_since: Vec<Ref>,
    /// What an entry of a source with `built_by`, `scenarios` or `open_while` has to add to its state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_evidence: Option<RowEvidence>,
    /// Of a section of the design that is to be built: how far it is built beside what is written of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub design: Option<DesignProgress>,
}

impl ListedItem {
    pub(crate) fn new(item: Item, judged: Judged, design: Option<DesignProgress>) -> ListedItem {
        ListedItem {
            item,
            state: judged.state,
            grounds: judged.grounds,
            not_looked_at_since: judged.not_looked_at_since,
            row_evidence: judged.row_evidence.map(|evidence| *evidence),
            design,
        }
    }
}

/// The `items list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemListReport {
    pub items: Vec<ListedItem>,
    pub sources: Vec<Source>,
    /// What the states stand on.
    pub note: String,
    /// The repositories, in them the works, and the lines about items that were not read: no state says anything of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_compared: Vec<NotCompared>,
    /// How many private works there are that the caller may not read. No state counts them. The number is that of all of them,
    /// whatever this answer lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_not_counted: Option<usize>,
}

impl Report for ItemListReport {}

/// The items of a repository, those of the configured sources first.
#[derive(Debug, Default)]
pub struct Items {
    pub items: Vec<Item>,
    pub sources: Vec<Source>,
    /// The ids the sources have retired, each with where it went: nowhere when it is dropped, one id when it is the same
    /// item under that name, several when it is split. An id here can be on an item too, and an id named here need be none.
    pub retired: BTreeMap<String, Vec<String>>,
    /// The plain values of a retired id that name no item and no retired id of its source: a line may know one as an id,
    /// and else it is a reason.
    pub(crate) retired_words: BTreeMap<String, Vec<String>>,
    /// Whether `canon.yaml` names a source `issues`, one that did not read too.
    pub(crate) names_issues: bool,
    /// The changes the flow tags of a scenario name, by the id of its item.
    pub(crate) changes: HashMap<String, Vec<String>>,
    /// The places the brief of a change links where nothing is now, by the change.
    pub(crate) old_places: HashMap<String, Vec<OldPlace>>,
    /// What the entries of the sources with `built_by`, `scenarios` or `open_while` say of themselves, by the id of the item.
    pub(crate) rows: HashMap<String, SourceRow>,
    /// The scenarios a person retired or superseded, each with what replaced it; read where there are such entries.
    pub(crate) closed: HashMap<String, Vec<String>>,
}

/// What an entry says of what it is built by.
#[derive(Debug, Clone, Default)]
pub(crate) struct SourceRow {
    /// `built_by: scenarios`.
    pub(crate) is_by_scenarios: bool,
    /// Whether a brief that names it puts its scenarios below it: the source has `built_by` or `scenarios`.
    takes_briefs: bool,
    /// The scenarios its `scenarios` member lists, as they are written.
    listed: Vec<String>,
    /// The member `open_while` names, when it holds something.
    pub(crate) still_open: Option<String>,
    /// The ids it lists that are no scenario.
    pub(crate) unknown: Vec<String>,
    /// The scenarios it lists that a person retired or superseded, by the ids of their items.
    pub(crate) closed_listed: Vec<String>,
}

/// A section a brief links that is not there any more: it moved, was renamed or is gone. Only a line, or the same id at another
/// place, says which item it is now.
#[derive(Debug)]
pub(crate) struct OldPlace {
    pub(crate) path: String,
    pub(crate) anchor: String,
    /// The ids it had if it was an item, by the sources that read its file now.
    pub(crate) ids: Vec<String>,
    /// Whether its file is gone too.
    pub(crate) is_file_gone: bool,
}

/// A source that could not be read.
#[derive(Debug)]
pub struct LeftOut {
    pub source: String,
    pub error: CliError,
}

pub(crate) fn invalid(place: &str, why: impl std::fmt::Display) -> CliError {
    refused("ITEM_SOURCE_INVALID", format!("{place}: {why}")).hint(atip::Hint::text(
        "fix the file or the entry of `items.sources` in canon.yaml the message names, then run the command again",
    ))
}

/// Whether `id` can stand behind the `#` of an item's id.
pub(crate) fn is_item_name(id: &str) -> bool {
    !id.is_empty() && !id.contains(|c: char| c == '#' || c.is_whitespace() || c.is_control())
}

/// Whether `id` names an issue or pull request of a git host by its number, `issues#<number>`.
pub(crate) fn is_issue(id: &str) -> bool {
    let number = id.strip_prefix("issues#");
    number.is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// Reads `--below`: `<source>#<item>`.
pub(crate) fn parse_item_id(text: &str) -> Result<String, String> {
    match text.split_once('#') {
        Some((source, item)) if is_item_name(source) && is_item_name(item) => Ok(text.to_string()),
        _ => Err("an item is `<source>#<item>`, as `canon items list` shows it".to_string()),
    }
}

/// Reads what a work can be about: an item, `directive:<number>` or an address.
pub(crate) fn parse_target(text: &str) -> Result<String, String> {
    let is_word = !text.contains(|c: char| c.is_whitespace() || c.is_control());
    let is_directive = text
        .strip_prefix(super::compare::DIRECTIVE)
        .is_some_and(|number| !number.is_empty() && !number.contains('#'));
    let is_address = text
        .split_once("://")
        .is_some_and(|(scheme, rest)| !scheme.is_empty() && !rest.is_empty());
    if is_word && (is_directive || is_address) {
        return Ok(text.to_string());
    }
    parse_item_id(text)
}
