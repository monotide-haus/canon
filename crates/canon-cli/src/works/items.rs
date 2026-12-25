//! The items of a repository: what a work can be about. An item is read from the file that holds it, and nobody keeps a list
//! of items beside those files.
//!
//! | source | an item is | above it |
//! |---|---|---|
//! | `headings` of `items.sources` | a `#` heading that ends in one `{#name}` | the nearest heading around it that is an item |
//! | `json` of `items.sources` | an entry of a list | the entry or item its `parent` member names |
//! | [`SCENARIOS`] | a scenario of a spec root, `scenario#<root>/<id>` | the sections the brief of its flow step links |
//! | [`STANDING`] | a standing subject of every repository | nothing |
//!
//! An id is on one item: the second one is refused with both places. A source that cannot be read as it is configured is
//! refused with the file and the place, so that no item is missing without a word.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use canon_model::files::canon_yaml::{ItemSource, ItemsSection};
use canon_model::work_event::NotCompared;
use canon_model::{path_glob, paths};
use canon_store::code_commit;
use canon_store::git::GitCall;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

pub use super::item_state::ItemState;
use super::item_state::{self, Ground, Judged, Ref, States};
use crate::brief_refs::{
    anchors_of, glob_matches, headings_of, id_at_end, linked_parts, normalize,
};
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
}

impl ListedItem {
    fn new(item: Item, judged: Judged) -> ListedItem {
        ListedItem {
            item,
            state: judged.state,
            grounds: judged.grounds,
            not_looked_at_since: judged.not_looked_at_since,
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
    /// The changes the flow tags of a scenario name, by the id of its item.
    pub(crate) changes: HashMap<String, Vec<String>>,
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

/// `items.sources` of the `canon.yaml` in `repo`, or of the one `commit` has.
fn configured(repo: &Path, commit: Option<&str>) -> Result<Vec<ItemSource>, CliError> {
    let committed = commit.and_then(|commit| blob(repo, commit, "canon.yaml").ok());
    let read = match committed {
        Some(text) => Ok(text),
        // on a server the settings are no file of the code
        None => canon_store::eio::read_to_string(repo.join("canon.yaml")),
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
    String::from_utf8(file.stdout).map_err(|error| Error::new(ErrorKind::InvalidData, error))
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
        })
    }

    fn text(&self, path: &str) -> std::io::Result<String> {
        match &self.at {
            Some((commit, _)) => blob(self.repo, commit, path),
            None => crate::git_rev::read_text(self.repo, path),
        }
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

/// The section of an anchor: the item it is in, by the file and the anchor's name.
type Sections = HashMap<(String, String), Vec<String>>;

/// The items the configured sources hold, while they are read.
struct Reading<'r> {
    files: Files<'r>,
    found: Items,
    sections: Sections,
}

impl Reading<'_> {
    /// Takes away what was read of `source`.
    fn leave_out(&mut self, source: &str, error: CliError, left_out: &mut Vec<LeftOut>) {
        self.found.items.retain(|item| item.source != source);
        self.found.sources.retain(|held| held.id != source);
        for items in self.sections.values_mut() {
            items.retain(|item| item.split_once('#').is_none_or(|(of, _)| of != source));
        }
        left_out.push(LeftOut {
            source: source.to_string(),
            error,
        });
    }

    fn source(&mut self, source: &ItemSource, place: &str) -> Result<(), CliError> {
        let before = self.found.items.len();
        let (kind, headings_without_id) = match (&source.headings, &source.json) {
            (Some(glob), None) => {
                for (key, value) in [
                    ("list", &source.list),
                    ("item", &source.item),
                    ("title", &source.title),
                    ("parent", &source.parent),
                ] {
                    if value.is_some() {
                        return Err(invalid(
                            &format!("{place}.{key}"),
                            "only a `json` source has this key",
                        ));
                    }
                }
                let without = self.headings(&source.id, glob, &format!("{place}.headings"))?;
                (SourceKind::Headings, Some(without))
            }
            (None, Some(path)) => {
                self.entries(source, path, place)?;
                (SourceKind::Json, None)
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
        });
        Ok(())
    }

    /// Reads the headings of the files `glob` matches; how many of them carry no id.
    fn headings(&mut self, source: &str, glob: &str, place: &str) -> Result<usize, CliError> {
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
                let id = format!("{source}#{name}");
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
                    source: source.to_string(),
                    path: Some(path.clone()),
                    line: Some(line),
                    pointer: None,
                });
                around.push((heading.level, id.clone()));
                item_at.push((heading.line, Some(id)));
            }
            for (anchor, line) in anchors_of(&text) {
                let at = item_at.partition_point(|(heading, _)| *heading <= line);
                if let Some((_, Some(item))) = at.checked_sub(1).and_then(|at| item_at.get(at)) {
                    self.sections
                        .entry((path.clone(), anchor))
                        .or_default()
                        .push(item.clone());
                }
            }
        }
        Ok(without)
    }

    fn entries(&mut self, source: &ItemSource, path: &str, place: &str) -> Result<(), CliError> {
        let text = self.files.read(path, &format!("{place}.json"))?;
        let document: Value = serde_json::from_str(&text)
            .map_err(|e| invalid(path, format!("it is not JSON: {e}")))?;
        let list = source.list.as_deref().unwrap_or_default();
        let Some(entries) = document.pointer(list).and_then(Value::as_array) else {
            return Err(invalid(
                &format!("{place}.list"),
                format!("`{path}` holds no list at `{list}`"),
            ));
        };
        for (index, entry) in entries.iter().enumerate() {
            let pointer = format!("{list}/{index}");
            let at = format!("{path} {pointer}");
            let member = |name: &str| match entry.get(name) {
                Some(Value::String(text)) => Ok(Some(text.clone())),
                Some(Value::Number(number)) => Ok(Some(number.to_string())),
                None | Some(Value::Null) => Ok(None),
                Some(_) => Err(invalid(
                    &at,
                    format!("`{name}` is neither text nor a number"),
                )),
            };
            let required = |name: &str| {
                member(name)?.ok_or_else(|| invalid(&at, format!("the entry has no `{name}`")))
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
            let above = match &source.parent {
                Some(parent) => member(parent)?,
                None => None,
            };
            self.found.items.push(Item {
                id: format!("{}#{name}", source.id),
                source: source.id.clone(),
                title,
                above: above
                    .map(|above| {
                        if above.contains('#') {
                            above
                        } else {
                            format!("{}#{above}", source.id)
                        }
                    })
                    .into_iter()
                    .collect(),
                path: Some(path.to_string()),
                line: None,
                pointer: Some(pointer),
            });
        }
        Ok(())
    }

    /// Reads the scenarios of every spec root.
    fn scenarios(&mut self) -> Result<(), CliError> {
        let repo = self.files.repo;
        let before = self.found.items.len();
        let roots = crate::inventory::load_spec_roots(&repo.join("canon.yaml"))
            .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
        let mut linked: HashMap<String, Vec<String>> = HashMap::new();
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
                            let sections = sections_of_brief(repo, change, &self.sections)?;
                            linked.insert(change.to_string(), sections);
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
        self.found.sources.push(Source {
            id: SCENARIOS.to_string(),
            kind: SourceKind::Scenarios,
            items: self.found.items.len() - before,
            headings_without_id: None,
        });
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
        });
    }
}

/// The items whose sections the brief of `change` links; none for a change without a brief.
fn sections_of_brief(
    repo: &Path,
    change: &str,
    sections: &Sections,
) -> Result<Vec<String>, CliError> {
    if sections.is_empty() || canon_model::ChangeId::parse(change).is_err() {
        return Ok(Vec::new());
    }
    let directory = format!("{}/{change}", paths::CHANGES_DIR);
    let path = format!("{directory}/brief.md");
    let text = match canon_store::eio::read_to_string(repo.join(&path)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(crate::change_read::read_failed(&path, &e)),
    };
    Ok(linked_parts(&directory, &text)
        .iter()
        .filter_map(|part| sections.get(part))
        .flatten()
        .cloned()
        .collect())
}

impl Items {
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
        };
        let mut left_out: Vec<LeftOut> = Vec::new();
        let mut seen = HashSet::from([SCENARIOS, STANDING]);
        for (index, source) in configured.iter().enumerate() {
            let place = format!("canon.yaml `items.sources[{index}]`");
            let read = if seen.insert(&source.id) {
                reading.source(source, &place)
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
        if let Err(error) = reading.scenarios() {
            reading.leave_out(SCENARIOS, error, &mut left_out);
        }
        reading.standing();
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

fn list(args: &ItemListArgs) -> Result<(ItemListReport, PageMeta), CliError> {
    let page = args.page.page();
    crate::paging::resume("items list", &page)?;
    let repo = resolve_repo_root(&args.repo);
    let items = Items::read(&repo)?;
    let states = States::read(&repo, &items, &[])?;
    let Items { items, sources, .. } =
        items.select(args.source.as_deref(), args.below.as_deref())?;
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
            }
            if let Some(line) = meta.human_line() {
                println!("{line}");
            }
            for source in &report.sources {
                if let Some(without @ 1..) = source.headings_without_id {
                    println!("{without} heading(s) of `{}` have no id and are no items: `## Title {{#name}}` makes one", source.id);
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
