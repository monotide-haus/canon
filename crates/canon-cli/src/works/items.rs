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

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

use canon_model::files::canon_yaml::{HeadingIds, ItemSource, ItemsSection};
use canon_model::work_event::NotCompared;
use canon_model::{path_glob, paths, ProjectId, RecordKind, ScenarioId, ScenarioState};
use canon_store::code_commit;
use canon_store::git::GitCall;
use canon_store::snapshot::Snapshot;
use schemars::JsonSchema;
use serde::{Deserialize as _, Serialize};
use serde_json::Value;

pub use super::item_state::ItemState;
use super::item_state::{self, Ground, Judged, Ref, RowEvidence, States};
use crate::brief_refs::{
    anchors_of, cited_words, glob_matches, headings_of, id_at_end, linked_parts, normalize,
};
use crate::cat_file::CatFile;
use crate::cli::items::ItemListArgs;
use crate::cli_error::{refused, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::paging::PageMeta;

/// The source of the scenarios.
pub(crate) const SCENARIOS: &str = "scenario";
/// The source of the standing subjects.
const STANDING: &str = "standing";

/// The standing subjects every repository has: what a survey or a cleanup is about.
const SUBJECTS: [(&str, &str); 10] = [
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
}

impl ListedItem {
    fn new(item: Item, judged: Judged) -> ListedItem {
        ListedItem {
            item,
            state: judged.state,
            grounds: judged.grounds,
            not_looked_at_since: judged.not_looked_at_since,
            row_evidence: judged.row_evidence.map(|evidence| *evidence),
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

fn invalid(place: &str, why: impl std::fmt::Display) -> CliError {
    refused("ITEM_SOURCE_INVALID", format!("{place}: {why}")).hint(atip::Hint::text(
        "fix the file or the entry of `items.sources` in canon.yaml the message names, then run the command again",
    ))
}

/// Whether `id` can stand behind the `#` of an item's id.
fn is_item_name(id: &str) -> bool {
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

/// The scenarios a person retired or superseded, by the id of the item, each with what replaced it.
fn closed_scenarios(repo: &Path) -> Result<HashMap<String, Vec<String>>, CliError> {
    let records = Snapshot::new(&repo.join(paths::LEDGER_DIR));
    let read = records
        .ledger(RecordKind::ScenarioState)
        .map_err(|error| crate::read_cause::repo_error(error.to_string()))?;
    // one that does not read is the gate's to report
    let states = read
        .records
        .iter()
        .filter_map(|raw| ScenarioState::deserialize(&raw.0).ok());
    let id = |root: &ProjectId, scenario: &ScenarioId| {
        format!("{SCENARIOS}#{}/{}", root.as_str(), scenario.as_str())
    };
    Ok(states
        .map(|state| {
            let by = state.superseded_by.iter();
            let by = by.map(|by| id(&state.project_id, by)).collect();
            (id(&state.project_id, &state.scenario_id), by)
        })
        .collect())
}

/// `items.sources` of the `canon.yaml` in `repo`, or of the one `commit` has; a commit without one names no source.
fn configured(repo: &Path, commit: Option<&str>) -> Result<Vec<ItemSource>, CliError> {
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
            )))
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

/// The text of the file at `path` in `commit`.
fn blob(repo: &Path, commit: &str, path: &str) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind};
    let file = GitCall::new(repo)
        .args(["cat-file", "blob", &format!("{commit}:./{path}")])
        .run()
        .map_err(|error| {
            let kind = if error.is_exit() {
                ErrorKind::NotFound
            } else {
                ErrorKind::Other
            };
            Error::new(kind, error)
        })?;
    utf8(file.stdout)
}

fn utf8(bytes: Vec<u8>) -> std::io::Result<String> {
    String::from_utf8(bytes)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// Whether a glob can match a file below the folder `folder`.
fn enters(glob: &str, folder: &str) -> bool {
    let mut parts = folder.split('/');
    for wanted in glob.trim_start_matches("./").split('/') {
        match parts.next() {
            Some(part) if wanted != "**" => {
                if !path_glob::matches_rooted(wanted, part) {
                    return false;
                }
            }
            _ => return true,
        }
    }
    false
}

/// The files the sources are read from: the working tree's, or on a server those of the commit that is judged; or those of
/// any commit.
struct Files<'r> {
    repo: &'r Path,
    /// The commit that was asked for, and its files.
    at: Option<(&'r str, Vec<String>)>,
    /// The symbolic links of the commit; `None` for a working tree, where the file system says it.
    links: Option<HashSet<String>>,
    /// The process that reads the files of `at`.
    objects: Option<RefCell<CatFile>>,
}

impl<'r> Files<'r> {
    /// The files of `commit`.
    fn of_commit(repo: &'r Path, commit: &'r str) -> Result<Files<'r>, CliError> {
        let listed = GitCall::new(repo)
            .args(["ls-tree", "-r", "-z", commit])
            .tree_listing()
            .run()
            .map_err(|error| {
                crate::git_rev::no_commit(format!(
                    "git cannot list the files of the commit {commit}: {error}"
                ))
            })?;
        let (mut files, mut links) = (Vec::new(), HashSet::new());
        for entry in String::from_utf8_lossy(&listed.stdout).split('\0') {
            let Some((entry, path)) = entry.split_once('\t') else {
                continue;
            };
            if entry.starts_with("120000 ") {
                links.insert(path.to_string());
            }
            files.push(path.to_string());
        }
        Ok(Files {
            repo,
            at: Some((commit, files)),
            links: Some(links),
            objects: CatFile::spawn(repo).ok().map(RefCell::new),
        })
    }

    fn text(&self, path: &str) -> std::io::Result<String> {
        let Some((commit, _)) = &self.at else {
            return crate::git_rev::read_text(self.repo, path);
        };
        if let Some(objects) = &self.objects {
            let read = objects.borrow_mut().read(&format!("{commit}:./{path}"))?;
            if let Some((_, bytes)) = read.filter(|(kind, _)| kind == "blob") {
                return utf8(bytes);
            }
        }
        // what the batch does not have here, git may still fetch
        blob(self.repo, commit, path)
    }

    fn new(repo: &'r Path) -> Result<Files<'r>, CliError> {
        let links = match (code_commit::named(), code_commit::links(repo)) {
            (None, _) => None,
            (Some(_), Some(links)) => Some(links.into_iter().collect()),
            (Some(commit), None) => {
                return Err(crate::read_cause::repo_error(format!(
                    "git cannot list the files of the commit {commit}"
                )))
            }
        };
        Ok(Files {
            repo,
            at: None,
            links,
            objects: None,
        })
    }

    /// The files `glob` matches, sorted. The records under `.canon/` hold no items of this kind.
    fn matching(&self, glob: &str, place: &str) -> Result<Vec<String>, CliError> {
        let files = match &self.at {
            Some((_, files)) => Some(files.clone()),
            None => crate::git_rev::worktree_files(self.repo),
        };
        let Some(files) = files else {
            return Err(invalid(
                place,
                "git cannot list the files of the repository, so nothing can match",
            ));
        };
        let records = format!("{}/", paths::CANON_DIR);
        let mut matched: BTreeSet<String> = BTreeSet::new();
        for file in files.iter().filter(|file| !file.starts_with(&records)) {
            let matches = glob_matches(glob, file);
            if (matches || enters(glob, file)) && self.is_link(file) {
                if matches || self.leads_to_a_folder(file, &files) {
                    return Err(invalid(
                        place,
                        format!("`{file}` is a symbolic link on the way of `{glob}`, and canon follows none: name the files it leads to by their own path"),
                    ));
                }
            } else if matches {
                matched.insert(file.clone());
            }
        }
        if matched.is_empty() {
            return Err(invalid(
                place,
                format!("`{glob}` matches no file of the repository"),
            ));
        }
        Ok(matched.into_iter().collect())
    }

    /// Whether `path` itself is a symbolic link.
    fn is_link(&self, path: &str) -> bool {
        match &self.links {
            Some(links) => links.contains(path),
            None => std::fs::symlink_metadata(self.repo.join(path))
                .is_ok_and(|metadata| metadata.is_symlink()),
        }
    }

    /// Whether a symbolic link is on the way to `path`.
    fn through_a_link(&self, path: &str) -> bool {
        path.match_indices('/')
            .map(|(at, _)| &path[..at])
            .chain([path])
            .any(|part| self.is_link(part))
    }

    /// Whether the symbolic link `link` leads to a folder, or out of the repository, where a commit cannot say what there is.
    /// `files` are those of the repository.
    fn leads_to_a_folder(&self, link: &str, files: &[String]) -> bool {
        if self.links.is_none() {
            return self.repo.join(link).is_dir();
        }
        let Ok(target) = self.text(link) else {
            return true;
        };
        let beside = link.rsplit_once('/').map_or("", |(folder, _)| folder);
        match normalize(&format!("{beside}/{target}")).filter(|_| !target.starts_with('/')) {
            Some(to) => files.iter().any(|file| {
                to.is_empty()
                    || file
                        .strip_prefix(&to)
                        .is_some_and(|rest| rest.starts_with('/'))
            }),
            None => true,
        }
    }

    fn read(&self, path: &str, place: &str) -> Result<String, CliError> {
        if !crate::texts::contained(self.repo, path) || self.through_a_link(path) {
            return Err(invalid(
                place,
                format!("`{path}` is not a plain path to a file of the repository: it leaves it, or a symbolic link is on the way"),
            ));
        }
        self.text(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => invalid(place, format!("`{path}` does not exist")),
            std::io::ErrorKind::InvalidData => {
                invalid(place, format!("`{path}` is not UTF-8 text"))
            }
            std::io::ErrorKind::IsADirectory => invalid(place, format!("`{path}` is a directory")),
            _ => crate::change_read::read_failed(path, &e),
        })
    }
}

/// The text of a member that is text or a number.
fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// The member `name` of the entry at `at`; `None` when it has none.
fn member(entry: &Value, name: &str, at: &str) -> Result<Option<String>, CliError> {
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
fn is_particles(text: &str) -> bool {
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
            format!("`{name}` says what is still missing, and it is a number or a boolean: write a text, a list or nothing"),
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
            format!("`{list}` holds two `*`: the lists inside the entries of one list are all that is read"),
        )),
    }
}

/// What the source says of one retired id.
#[derive(Debug, Default)]
struct Named {
    /// The texts of `to`, `movedTo` and `newId`: they say where it went, so each that can be an id is one, item or not.
    moved: Vec<String>,
    /// The plain value: an id when it names an item, a retired id or an id a line knows, else a reason.
    plain: Vec<String>,
}

/// The retired ids of one source, by name, each with the words it names.
type Marks = BTreeMap<String, Named>;

/// Adds what the member `name` of the holder at `at` says: a list of ids, a list of entries whose member `key` is the id,
/// or an object by id. An id that can be no item's, one with white space for example, is passed over.
fn read_marks(
    held: &Value,
    name: &str,
    key: &str,
    at: &str,
    marks: &mut Marks,
) -> Result<(), CliError> {
    let mut mark = |id: String, entry: &Value| {
        if is_item_name(&id) {
            named_by(entry, marks.entry(id).or_default());
        }
    };
    match held {
        Value::Null => {}
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                let place = || format!("{at}, `{name}` entry {index}");
                if entry.is_object() {
                    let id = entry.get(key).and_then(text_of).ok_or_else(|| {
                        invalid(
                            &place(),
                            format!("the entry has no `{key}` that is text or a number"),
                        )
                    })?;
                    mark(id, entry);
                } else {
                    let id = text_of(entry).ok_or_else(|| {
                        invalid(
                            &place(),
                            "it is neither a retired id nor an entry that has one",
                        )
                    })?;
                    mark(id, &Value::Null);
                }
            }
        }
        Value::Object(by_id) => {
            for (id, named) in by_id {
                mark(id.clone(), named);
            }
        }
        _ => {
            return Err(invalid(
                &format!("{at}, `{name}`"),
                "it holds neither a list nor an object of retired ids",
            ))
        }
    }
    Ok(())
}

/// Adds to `named` what the entry of a retired id names: its `to`, `movedTo` and `newId`, or its plain value; text or a list
/// of texts.
fn named_by(entry: &Value, named: &mut Named) {
    fn texts(value: &Value) -> impl Iterator<Item = String> + '_ {
        let values = value
            .as_array()
            .map_or(std::slice::from_ref(value), Vec::as_slice);
        values.iter().filter_map(text_of)
    }
    match entry {
        Value::Object(held) => {
            let members = ["to", "movedTo", "newId"].iter();
            let members = members.filter_map(|member| held.get(*member));
            named.moved.extend(members.flat_map(texts));
        }
        value => named.plain.extend(texts(value)),
    }
}

/// The section of an anchor: the item it is in, by the file and the anchor's name.
type Sections = HashMap<(String, String), Vec<String>>;

/// The items the configured sources hold, while they are read.
struct Reading<'r> {
    files: Files<'r>,
    found: Items,
    sections: Sections,
    /// The JSON files read so far, by their path: several sources read lists of one file.
    documents: HashMap<String, Rc<Value>>,
}

impl Reading<'_> {
    /// Takes away what was read of `source`.
    fn leave_out(&mut self, source: &str, error: CliError, left_out: &mut Vec<LeftOut>) {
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
    fn source(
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
                ))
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
    fn headings(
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
                        format!("the heading ends in two ids, `{{#{other}}}` and `{{#{name}}}`: an item has one"),
                    ));
                }
                if !is_item_name(&name) {
                    return Err(invalid(
                        &format!("{path}:{line}"),
                        format!("`{{#{name}}}` is no id of an item: it holds a `#` or a control character"),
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

    /// Reads the entries of the JSON file at `path`; how many ids the source has retired, when it names where they are.
    fn entries(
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
                        ))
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
    fn entry(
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
                format!("`{key}` is `{name}`, which is no id of an item: it is empty or holds white space, a `#` or a control character"),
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

    /// Says where each id of `marks` went: the ids its `to`, `movedTo` or `newId` name, and of its plain value those that the
    /// source `source` knows, which are its items (those from `before` on) and the ids it has retired. A plain value that
    /// could be an id and is neither is kept in [`Items::retired_words`] for the lines to say. How many ids are retired.
    fn retire(&mut self, source: &str, before: usize, marks: &Marks) -> usize {
        let prefix = format!("{source}#");
        let items: HashSet<&str> = self.found.items[before..]
            .iter()
            .filter_map(|item| item.id.strip_prefix(&prefix))
            .collect();
        for (name, named) in marks {
            let (mut to, mut words) = (Vec::new(), Vec::new());
            let moved = named.moved.iter().map(|target| (target, true));
            let plain = named.plain.iter().map(|target| (target, false));
            for (target, is_moved) in moved.chain(plain) {
                let target = target.strip_prefix(&prefix).unwrap_or(target);
                if target == name {
                    continue;
                }
                let is_known = items.contains(target) || marks.contains_key(target);
                let full = if is_known || is_item_name(target) {
                    format!("{prefix}{target}")
                } else if parse_item_id(target).is_ok() {
                    target.to_string()
                } else {
                    continue;
                };
                let held = if is_known || is_moved {
                    &mut to
                } else {
                    &mut words
                };
                if !held.contains(&full) {
                    held.push(full);
                }
            }
            if !words.is_empty() {
                self.found
                    .retired_words
                    .insert(format!("{prefix}{name}"), words);
            }
            self.found.retired.insert(format!("{prefix}{name}"), to);
        }
        marks.len()
    }

    /// The items whose sections the brief of `change` links, and the places it links where nothing is now; none for a change
    /// without a brief. `all` are the configured sources.
    fn linked(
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

    /// Reads the scenarios of every spec root. `all` are the configured sources.
    fn scenarios(&mut self, all: &[ItemSource]) -> Result<(), CliError> {
        let repo = self.files.repo;
        let before = self.found.items.len();
        let roots = crate::inventory::load_spec_roots(&repo.join("canon.yaml"))
            .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
        let mut linked: HashMap<String, Vec<String>> = HashMap::new();
        let root_ids: Vec<String> = roots.iter().map(|root| root.id.to_string()).collect();
        for root in roots {
            let mut files: Vec<_> = canon_fmt::util::feature_files(&root.root).collect();
            files.sort();
            for file in files {
                let shown = file
                    .strip_prefix(repo)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .replace('\\', "/");
                let scanned = crate::inventory::feature_file_scan(&file).ok_or_else(|| {
                    invalid(&shown, "the feature file cannot be read as UTF-8 text")
                })?;
                for scenario in &scanned.scan.scenarios {
                    let mut above: Vec<String> = Vec::new();
                    for flow in &scenario.flow_tags {
                        let Some((change, _)) = flow.split_once('.') else {
                            continue;
                        };
                        if !linked.contains_key(change) {
                            let (sections, old) = self.linked(change, all)?;
                            linked.insert(change.to_string(), sections);
                            if !old.is_empty() {
                                self.found.old_places.insert(change.to_string(), old);
                            }
                        }
                        for section in &linked[change] {
                            if !above.contains(section) {
                                above.push(section.clone());
                            }
                        }
                    }
                    let id = format!("{SCENARIOS}#{}/{}", root.id, scenario.scenario_id);
                    let mut changes: Vec<String> = Vec::new();
                    for flow in &scenario.flow_tags {
                        if let Some((change, _)) = flow.split_once('.') {
                            if !changes.iter().any(|held| held == change) {
                                changes.push(change.to_string());
                            }
                        }
                    }
                    self.found.changes.insert(id.clone(), changes);
                    self.found.items.push(Item {
                        id,
                        source: SCENARIOS.to_string(),
                        title: scenario.title.clone(),
                        above,
                        path: Some(shown.clone()),
                        line: None,
                        pointer: None,
                    });
                }
            }
        }
        if !self.found.rows.is_empty() {
            self.list_below_rows(&root_ids, before)?;
        }
        self.found.sources.push(Source {
            id: SCENARIOS.to_string(),
            kind: SourceKind::Scenarios,
            items: self.found.items.len() - before,
            headings_without_id: None,
            retired: None,
        });
        Ok(())
    }

    /// Puts the scenarios each row lists below it, and what stands in the place of a superseded one of those below it. The
    /// scenarios are the items from `before` on; `roots` are the ids of the spec roots.
    fn list_below_rows(&mut self, roots: &[String], before: usize) -> Result<(), CliError> {
        let closed = closed_scenarios(self.files.repo)?;
        let scenarios: HashMap<String, usize> = self.found.items[before..]
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id.clone(), before + index))
            .collect();
        // those a brief already puts below a row
        let mut linked: HashMap<String, Vec<String>> = HashMap::new();
        for index in scenarios.values() {
            let scenario = &self.found.items[*index];
            for above in &scenario.above {
                if self.found.rows.contains_key(above) {
                    linked
                        .entry(above.clone())
                        .or_default()
                        .push(scenario.id.clone());
                }
            }
        }
        // by the id of the row, so that the order of `above` does not change between calls
        let mut ids: Vec<&String> = self.found.rows.keys().collect();
        ids.sort_unstable();
        let ids: Vec<String> = ids.into_iter().cloned().collect();
        let prefix = format!("{SCENARIOS}#");
        for id in ids {
            let Some(row) = self.found.rows.get_mut(&id) else {
                continue;
            };
            // each with what it was written as
            let mut open: Vec<(String, String)> = row
                .listed
                .iter()
                .map(|written| {
                    let full = match roots {
                        _ if written.starts_with(&prefix) => written.clone(),
                        [root] => format!("{prefix}{root}/{written}"),
                        _ => written.clone(),
                    };
                    (full, written.clone())
                })
                .collect();
            row.closed_listed = open
                .iter()
                .filter(|(full, _)| closed.contains_key(full))
                .map(|(full, _)| full.clone())
                .collect();
            let mut below = linked.remove(&id).unwrap_or_default();
            below.sort_unstable();
            open.extend(below.into_iter().map(|full| (full.clone(), full)));
            open.reverse();
            let mut seen = HashSet::new();
            while let Some((full, written)) = open.pop() {
                if !seen.insert(full.clone()) {
                    continue;
                }
                if let Some(by) = closed.get(&full) {
                    open.extend(by.iter().map(|by| (by.clone(), by.clone())));
                } else if let Some(index) = scenarios.get(&full) {
                    let above = &mut self.found.items[*index].above;
                    if !above.contains(&id) {
                        above.push(id.clone());
                    }
                } else {
                    row.unknown.push(written);
                }
            }
        }
        self.found.closed = closed;
        Ok(())
    }

    fn standing(&mut self) {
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
                    format!("the id `{}` is another source's; `{SCENARIOS}` and `{STANDING}` are canon's own", source.id),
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
    fn select(mut self, source: Option<&str>, below: Option<&str>) -> Result<Items, CliError> {
        if let Some(id) = source {
            if !self.sources.iter().any(|held| held.id == id) {
                return Err(
                    refused("ITEM_NOT_FOUND", format!("there is no source `{id}`"))
                        .field("/source")
                        .expected(self.sources.iter().map(|held| held.id.clone())),
                );
            }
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

/// Each entry of a source with `scenarios` that lists an id that is no scenario, with the ids; and apart from them each such
/// source that cannot be read, with why. Nothing is read in a repository without such a source, and settings that do not read
/// name none: the commands about items say why.
pub(crate) fn unlisted_scenarios(repo: &Path) -> (Vec<String>, Vec<String>) {
    let listing: Vec<String> = configured(repo, None)
        .unwrap_or_default()
        .into_iter()
        .filter(|source| source.scenarios.is_some())
        .map(|source| source.id)
        .collect();
    if listing.is_empty() {
        return Default::default();
    }
    let (items, left_out) = match Items::read_apart(repo) {
        Ok(read) => read,
        Err(error) => {
            let why = format!("the items cannot be read: {}", error.message());
            return (Vec::new(), vec![why]);
        }
    };
    let mut entries: Vec<String> = items
        .rows
        .iter()
        .filter(|(_, row)| !row.unknown.is_empty())
        .map(|(id, row)| format!("{id}: {}", row.unknown.join(", ")))
        .collect();
    entries.sort_unstable();
    let unread = left_out
        .iter()
        .filter(|out| out.source == SCENARIOS || listing.contains(&out.source))
        .map(|out| format!("{}: {}", out.source, out.error.message()))
        .collect();
    (entries, unread)
}

fn list(args: &ItemListArgs) -> Result<(ItemListReport, PageMeta), CliError> {
    let page = args.page.page();
    crate::paging::resume("items list", &page)?;
    let repo = resolve_repo_root(&args.repo);
    let items = Items::read(&repo)?;
    let states = States::read(&repo, &items, &[])?;
    let Items { items, sources, .. } =
        items.select(args.source.as_deref(), args.below.as_deref())?;
    states.ask(items.iter().map(|item| item.id.as_str()));
    let items = items
        .into_iter()
        .map(|item| {
            let judged = states.judged(&item.id);
            ListedItem::new(item, judged)
        })
        .filter(|listed| args.item_state.is_none_or(|wanted| wanted == listed.state))
        .collect();
    let (items, meta) = crate::paging::paginate(
        "items list",
        items,
        |listed: &ListedItem| listed.item.id.clone(),
        &page,
    )?;
    let report = ItemListReport {
        items,
        sources,
        note: item_state::SAID.to_string(),
        not_compared: states.not_compared,
        private_not_counted: Some(states.private_not_counted).filter(|count| *count > 0),
    };
    Ok((report, meta))
}

/// What [`RowEvidence`] holds, a line each, for people.
fn said_of_row(evidence: &RowEvidence) -> Vec<String> {
    let mut said = Vec::new();
    if let Some(member) = &evidence.still_open {
        said.push(format!("not built: `{member}` says what is still missing"));
    }
    let mut named = |what: &str, ids: &[String]| {
        if !ids.is_empty() {
            said.push(format!("{what}: {}", ids.join(", ")));
        }
    };
    named("no scenario has the id", &evidence.unknown_scenarios);
    named("retired and left out", &evidence.retired_scenarios);
    let superseded: Vec<String> = evidence
        .superseded_scenarios
        .iter()
        .map(|old| format!("{} by {}", old.id, old.by.join(" and ")))
        .collect();
    named("superseded", &superseded);
    named(
        "evidence the gate refuses as stale",
        &evidence.stale_evidence,
    );
    named("counted with a missing test", &evidence.missing_tests);
    let beside: Vec<String> = evidence
        .beside
        .iter()
        .filter_map(|ground| match ground {
            Ground::Work { id, .. } => Some(format!("work {id}")),
            Ground::Row { work, .. } => Some(format!("survey {work}")),
            Ground::Line { .. } | Ground::Retired { .. } | Ground::Scenario { .. } => None,
        })
        .collect();
    named("shown, and no ground", &beside);
    said
}

pub(crate) fn run_list(args: &ItemListArgs) -> u8 {
    match list(args) {
        Ok((report, meta)) => {
            if args.json {
                crate::json_out::data_with_meta("items list", &report, meta.to_json());
                return 0;
            }
            for listed in &report.items {
                let item = &listed.item;
                let place = item
                    .path
                    .as_ref()
                    .map_or_default(|_| format!("  ({})", item.place()));
                let state = listed.state.as_str();
                let looked = match listed.not_looked_at_since.len() {
                    0 => String::new(),
                    count => format!("  not looked at since it changed: {count}"),
                };
                println!("{}  {}  {state}{place}{looked}", item.id, item.title);
                for said in listed.row_evidence.iter().flat_map(said_of_row) {
                    println!("  {said}");
                }
            }
            if let Some(line) = meta.human_line() {
                println!("{line}");
            }
            for source in &report.sources {
                if let Some(without @ 1..) = source.headings_without_id {
                    println!("{without} heading(s) of `{}` have no id and are no items: `## Title {{#name}}` makes one", source.id);
                }
                if let Some(retired @ 1..) = source.retired {
                    println!(
                        "`{}` has {retired} retired id(s), which are no items",
                        source.id
                    );
                }
            }
            println!("{}", report.note);
            if let Some(count) = report.private_not_counted {
                println!("{count} private work(s) you may not read are not counted");
            }
            for out in &report.not_compared {
                let work = out.work.as_ref().map_or_default(|work| format!(", {work}"));
                println!("not read: {}{work}: {}", out.repository, out.reason);
            }
            0
        }
        Err(e) => e.emit("canon items list", args.json),
    }
}
