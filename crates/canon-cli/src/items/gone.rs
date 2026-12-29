//! What a range of commits takes away from the items of a design, and what the change has to say of it
//! (`docs/design/020-plan-graph.md`, "Replacing a design"). [`compare`] is the rule and reads nothing; [`judge`] is what
//! `canon gate check --diff` says of a range; [`run_moved`] and [`run_back`] write the lines of `canon items replace --moved`
//! and `--back`.
//!
//! The range is compared from the last commit its two sides share ([`crate::gate_diff::ends`]): an item that one side lost
//! since they parted is not the other's loss. Scenarios are not compared: the gate has its own rules for them.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use canon_gate::{FailureClass, Violation};
use canon_model::{ItemContent, ItemEvent, ItemEventId};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::lines::is_way;
use super::say::Call;
use super::{Fate, Lines};
use crate::cat_file::CatFile;
use crate::cli::items::ItemReplaceArgs;
use crate::cli_error::CliError;
use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::shell::quote;
use crate::works::act;
use crate::works::items::{Item, Items, LeftOut, SourceKind, SCENARIOS};

/// An item of the base that no id of the head is, and of which nothing tells where it went.
pub(crate) struct Unsaid<'a> {
    pub item: &'a Item,
    /// The one place at the head where its section stands.
    pub place: Option<&'a Item>,
    /// Whether a line or a mark speaks of it and leads to no item there is.
    pub led_nowhere: bool,
}

/// How the items of the head stand to those of the base.
pub(crate) struct Compared<'a> {
    /// How many ids of the base are still there: they count as the same.
    pub kept: usize,
    /// How many are gone and have a line or a retired mark that leads to items there are, or to a drop.
    pub said: usize,
    pub unsaid: Vec<Unsaid<'a>>,
    /// The items of the head under an id that was gone, with no line that says it came back.
    pub reused: Vec<&'a Item>,
    /// The same for a source that was dropped and comes back with this change: its items by source.
    pub returning: BTreeMap<&'a str, Vec<&'a Item>>,
    /// The sources of the base that the settings of the head do not name.
    pub left: BTreeSet<&'a str>,
}

/// The items of `items` that are compared: those a file holds, without the scenarios and the sources in `apart`.
fn compared<'a: 'b, 'b>(
    items: &'a Items,
    apart: &'b HashSet<&'b str>,
) -> impl Iterator<Item = &'a Item> + 'b {
    items.items.iter().filter(|item| {
        item.path.is_some() && item.source != SCENARIOS && !apart.contains(item.source.as_str())
    })
}

/// The name of a section, without the path that `ids: file` puts before it.
fn section_name(item: &Item) -> &str {
    let name = item.id.split_once('#').map_or("", |(_, name)| name);
    let within = item
        .path
        .as_deref()
        .and_then(|path| name.strip_prefix(path)?.strip_prefix('/'));
    within.unwrap_or(name)
}

fn is_return(content: &ItemContent) -> bool {
    matches!(content, ItemContent::Same { item, to } if item == to)
}

/// Whether `line`, the last that says where `id` went, takes it elsewhere or drops it.
fn takes_away(line: &ItemEvent, id: &str) -> bool {
    !line.content.leads_to().iter().any(|to| to == id)
}

/// What a section is called, wherever it stands.
fn called(item: &Item) -> (&str, &str) {
    (section_name(item), &item.title)
}

/// The place at the head of each gone section that has exactly one, when no other gone section has the same: a section
/// under a new id with the same name and title, the one in the same file before any other. It is of the same source, unless
/// the source left. A section whose name and title also stand under an id that was there and still is has no such place.
fn places<'a>(
    gone: &[&'a Item],
    new: &[&'a Item],
    stayed: &HashSet<(&str, &str)>,
    left: &BTreeSet<&str>,
) -> HashMap<&'a str, &'a Item> {
    let mut by_name: HashMap<(&str, &str), Vec<&Item>> = HashMap::new();
    for item in new.iter().filter(|item| item.line.is_some()) {
        by_name.entry(called(item)).or_default().push(item);
    }
    let mut places: HashMap<&str, &Item> = HashMap::new();
    let mut claims: HashMap<&str, usize> = HashMap::new();
    for item in gone.iter().filter(|item| item.line.is_some()) {
        let name = called(item);
        let Some(named) = by_name.get(&name).filter(|_| !stayed.contains(&name)) else {
            continue;
        };
        let any_source = left.contains(item.source.as_str());
        let named = named
            .iter()
            .copied()
            .filter(|to| any_source || to.source == item.source);
        let mut here = named.clone().filter(|to| to.path == item.path);
        let mut anywhere = named;
        let ((Some(place), None, ..) | (None, _, Some(place), None)) =
            (here.next(), here.next(), anywhere.next(), anywhere.next())
        else {
            continue;
        };
        places.insert(&item.id, place);
        *claims.entry(&place.id).or_default() += 1;
    }
    places.retain(|_, place| claims[place.id.as_str()] == 1);
    places
}

/// Where a line stands among the lines of an item ([`ItemEvent::place`]).
type LineAt = (u32, DateTime<Utc>, ItemEventId);

/// Where the lines and retired marks of the head take an id, and whether that way ends.
struct Ways<'w> {
    lines: &'w Lines,
    head: &'w Items,
    /// The ids of the head.
    there: HashSet<&'w str>,
    /// The sources that did not read on one side: nobody can say what of them is there.
    apart: &'w HashSet<&'w str>,
    /// Of each source that left, the last time one of its items was said to have come back.
    returned: HashMap<&'w str, Option<LineAt>>,
}

impl<'w> Ways<'w> {
    fn is_there(&self, id: &str) -> bool {
        let source = id.split_once('#').map_or(id, |(source, _)| source);
        self.there.contains(id) || self.apart.contains(source)
    }

    /// The last line that counts as saying where `id` went. A line that drops a source counts only while the source is not
    /// in the settings and no item of it was said to have come back since.
    fn line(&self, id: &str) -> Option<&'w ItemEvent> {
        let lines: &'w Lines = self.lines;
        lines
            .of(id)
            .filter(|line| match &line.content {
                ItemContent::SourceDropped { source, .. } => self
                    .returned
                    .get(source.as_str())
                    .is_some_and(|back| back.is_none_or(|back| line.place() > back)),
                content => is_way(content),
            })
            .last()
    }

    /// Where the retired mark of `id` takes it.
    fn mark(&self, id: &str) -> Option<&'w [String]> {
        let (lines, head): (&'w Lines, &'w Items) = (self.lines, self.head);
        lines
            .mark(id)
            .or_else(|| head.retired.get(id).map(Vec::as_slice))
    }

    /// The ids `id` goes to; none of them for a drop.
    fn to(&self, id: &str) -> Option<&'w [String]> {
        match self.line(id) {
            Some(line) if matches!(line.content, ItemContent::Dropped { .. }) => Some(&[]),
            Some(line) => Some(line.content.leads_to()),
            None => self.mark(id),
        }
    }

    /// Whether every way from `id` by `to` ends at an item that is there, or at a drop. A circle ends nowhere.
    fn arrives<'i>(
        &self,
        id: &'i str,
        to: &'w [String],
        path: &mut Vec<&'i str>,
        arrived: &mut HashSet<&'i str>,
    ) -> bool
    where
        'w: 'i,
    {
        path.push(id);
        let all = to.iter().all(|next| {
            let next = next.as_str();
            if next == id {
                // a part that kept the id
                return self.is_there(id);
            }
            if path.contains(&next) {
                return false;
            }
            if arrived.contains(next) {
                return true;
            }
            match self.to(next) {
                // what was said before an id came back does not take it away again
                Some(to) if !self.is_there(next) || to.iter().any(|to| to == next) => {
                    self.arrives(next, to, path, arrived)
                }
                _ => self.is_there(next),
            }
        });
        path.pop();
        if all {
            arrived.insert(id);
        }
        all
    }
}

/// Compares the items of two commits: which ids are gone and of which of them `lines` or a retired mark of the head tell
/// where they went, and which ids that were gone are used again. The sources in `apart` did not read on one side.
///
/// A line speaks of a gone id when it is the last that says where the id went, and takes it elsewhere or drops it: a later
/// `same` of the id to itself, or a split that keeps it, says it was there again, so that it needs a new line. It tells
/// where the id went when following the lines and marks ends at items there are, or at drops.
pub(crate) fn compare<'a>(
    base: &'a Items,
    head: &'a Items,
    lines: &Lines,
    apart: &HashSet<&str>,
) -> Compared<'a> {
    let was: HashSet<&str> = compared(base, apart).map(|item| item.id.as_str()).collect();
    let is: HashSet<&str> = compared(head, apart).map(|item| item.id.as_str()).collect();
    let configured: HashSet<&str> = head.sources.iter().map(|held| held.id.as_str()).collect();
    let left: BTreeSet<&str> = base
        .sources
        .iter()
        .filter(|held| matches!(held.kind, SourceKind::Headings | SourceKind::Json))
        .map(|held| held.id.as_str())
        .filter(|id| !configured.contains(id) && !apart.contains(id))
        .collect();
    let returned = left
        .iter()
        .map(|source| {
            let of_source = lines
                .ids()
                .filter(|id| id.split_once('#').is_some_and(|(held, _)| held == *source));
            let back = of_source
                .flat_map(|id| lines.of(id))
                .filter(|line| is_return(&line.content))
                .map(ItemEvent::place)
                .max();
            (*source, back)
        })
        .collect();
    let ways = Ways {
        lines,
        head,
        there: head.items.iter().map(|item| item.id.as_str()).collect(),
        apart,
        returned,
    };
    // whether something is said of a gone id, and if so whether it leads somewhere
    let word = |id: &str| -> Option<bool> {
        let to = match ways.line(id).filter(|line| takes_away(line, id)) {
            Some(line) if matches!(line.content, ItemContent::Dropped { .. }) => return Some(true),
            Some(line) => line.content.leads_to(),
            None => {
                let is_marked = head.retired.contains_key(id)
                    && !(base.retired.contains_key(id)
                        && lines.of(id).any(|line| is_return(&line.content)));
                ways.mark(id).filter(|_| is_marked)?
            }
        };
        Some(ways.arrives(id, to, &mut Vec::new(), &mut HashSet::new()))
    };

    let gone: Vec<&Item> = compared(base, apart)
        .filter(|item| !is.contains(item.id.as_str()))
        .collect();
    let new: Vec<&Item> = compared(head, apart)
        .filter(|item| !was.contains(item.id.as_str()))
        .collect();
    let stayed: HashSet<(&str, &str)> = compared(base, apart)
        .filter(|item| item.line.is_some() && is.contains(item.id.as_str()))
        .map(called)
        .collect();
    let mut places = places(&gone, &new, &stayed, &left);
    let kept = was.len() - gone.len();
    let unsaid: Vec<Unsaid<'a>> = gone
        .iter()
        .copied()
        .filter_map(|item| {
            let said = word(&item.id);
            (said != Some(true)).then(|| Unsaid {
                item,
                place: places.remove(item.id.as_str()),
                led_nowhere: said.is_some(),
            })
        })
        .collect();
    // a source none of whose items was there at the base comes back with this change, so a line that once dropped it says
    // that each of its ids was gone
    let held: HashSet<&str> = compared(base, apart)
        .map(|item| item.source.as_str())
        .collect();
    let mut reused: Vec<&Item> = Vec::new();
    let mut returning: BTreeMap<&str, Vec<&Item>> = BTreeMap::new();
    for item in new {
        let is_back = !held.contains(item.source.as_str());
        let way = lines
            .of(&item.id)
            .filter(|line| (is_back || line.content.item().is_some()) && is_way(&line.content))
            .last();
        match way {
            Some(line) if !takes_away(line, &item.id) => {}
            Some(line) if line.content.item().is_none() => {
                returning.entry(&item.source).or_default().push(item);
            }
            Some(_) => reused.push(item),
            None if base.retired.contains_key(&item.id) => reused.push(item),
            None => {}
        }
    }
    Compared {
        kept,
        said: gone.len() - unsaid.len(),
        unsaid,
        reused,
        returning,
        left,
    }
}

/// The two sides of a range, and the lines beside the items of its head.
struct Sides {
    base_commit: String,
    /// `None` for the working tree.
    head_commit: Option<String>,
    base: Items,
    head: Items,
    lines: Lines,
    /// The sources that do not read at the base, and those that do not at the head.
    unread: Vec<LeftOut>,
    broken: Vec<LeftOut>,
}

/// What a range gives to compare.
enum Range {
    Compare(Box<Sides>),
    /// Neither side names a source of items.
    Nothing,
    /// The settings of the base do not read, so nothing of it can be compared; why.
    NoBase(CliError),
}

fn has_sources(items: &Items) -> bool {
    let mut sources = items.sources.iter();
    sources.any(|held| matches!(held.kind, SourceKind::Headings | SourceKind::Json))
}

impl Sides {
    fn read(repo: &Path, range: &str) -> Result<Range, CliError> {
        let crate::gate_diff::Ends {
            base: base_commit,
            head: head_commit,
            shared,
        } = crate::gate_diff::ends(repo, range)?;
        let (base, mut unread) = match Items::read_apart_at(repo, &base_commit) {
            Ok(read) => read,
            Err(error) if error.code() == "CONFIG_INVALID" => return Ok(Range::NoBase(error)),
            Err(error) => return Err(error),
        };
        unread.retain(|left| left.source != SCENARIOS);
        let lines = Lines::read(repo)?;
        // with no source and no line at all, no id can be gone or used again
        if !has_sources(&base) && unread.is_empty() && lines.is_empty() {
            return Ok(Range::Nothing);
        }
        let (head, mut broken) = match &head_commit {
            Some(commit) => Items::read_apart_at(repo, commit)?,
            None => Items::read_apart(repo)?,
        };
        broken.retain(|left| left.source != SCENARIOS);
        if !has_sources(&base) && !has_sources(&head) && unread.is_empty() && broken.is_empty() {
            return Ok(Range::Nothing);
        }
        if !shared {
            return Err(crate::gate_diff::unshared(range));
        }
        Ok(Range::Compare(Box::new(Sides {
            lines: lines.marked(&head),
            base_commit,
            head_commit,
            base,
            head,
            unread,
            broken,
        })))
    }

    /// The sources that did not read on one side.
    fn apart(&self) -> HashSet<&str> {
        let both = self.unread.iter().chain(&self.broken);
        both.map(|left| left.source.as_str()).collect()
    }

    /// The range by its two commits, as `items replace --diff` takes it.
    fn range(&self) -> String {
        match &self.head_commit {
            Some(head) => format!("{}..{head}", self.base_commit),
            None => self.base_commit.clone(),
        }
    }
}

/// Something `gate check --diff` says of the items and does not fail on.
pub(crate) struct Notice {
    pub kind: &'static str,
    pub message: String,
    pub items: Vec<String>,
    /// The lines a person reads below the message.
    pub shown: Vec<String>,
}

/// What `gate check --diff` says of the items of a range.
#[derive(Default)]
pub(crate) struct Judged {
    pub violations: Vec<Violation>,
    pub notices: Vec<Notice>,
}

fn refusal(class: FailureClass, subject: &str, code: &str, why: &str) -> Violation {
    Violation::new(class, subject, format!("{code}: {why}")).with_reason(code)
}

/// The violations of the ids that are gone with no word or used again.
fn refusals(sides: &Sides, found: &Compared<'_>) -> Vec<Violation> {
    let range = sides.range();
    let unsaid = |subject: &str, why: &str| {
        refusal(
            FailureClass::UncoveredCell,
            subject,
            "ITEM_GONE_UNSAID",
            why,
        )
    };
    let mut violations: Vec<Violation> = sides
        .broken
        .iter()
        .map(|left| {
            let why = format!(
                "the items of `{}` cannot be compared: {}",
                left.source,
                left.error.message()
            );
            refusal(
                FailureClass::MalformedEvidence,
                &left.source,
                left.error.code(),
                &why,
            )
        })
        .collect();
    // of a source that left the settings, the items whose section stands nowhere else: one line says the source is dropped
    let mut whole: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for Unsaid {
        item,
        place,
        led_nowhere,
    } in &found.unsaid
    {
        let replace = format!("canon items replace {}", quote(&item.id));
        let is_gone = if *led_nowhere {
            format!(
                "`{}` is gone and what is said of it leads to no item there is",
                item.id
            )
        } else {
            format!("`{}` is gone and nothing says where it went", item.id)
        };
        let why = match place {
            Some(place) => {
                let to = quote(&place.id);
                // the lines lead from there back to this id: the old id is said to be back before anything goes to it
                let first = if sides.lines.leads(&place.id, &item.id) {
                    format!("first `canon items replace {to} --same {to}`, then ")
                } else {
                    String::new()
                };
                format!(
                    "{is_gone}. Its section stands at `{}` only: {first}`{replace} --same {to} --diff {range}`; `canon items replace --moved --diff {range}` writes every such line at once",
                    place.id
                )
            }
            None if found.left.contains(item.source.as_str()) => {
                whole.entry(&item.source).or_default().push(&item.id);
                continue;
            }
            None => format!(
                "{is_gone}. Say which with `{replace} --diff {range}` and one of `--same <item>`, `--changed <item>`, `--split <item> --split <item>`, `--dropped --decision <reference>`"
            ),
        };
        violations.push(unsaid(&item.id, &why));
    }
    for (source, ids) in whole {
        let why = format!(
            "the source `{source}` left the settings and nothing says where {} of its items went: {}. One line says the source is dropped: `canon items replace --source {} --dropped --decision <reference> --diff {range}`; or say it of each with `canon items replace <item>`",
            ids.len(),
            ids.join(", "),
            quote(source)
        );
        violations.push(unsaid(source, &why));
    }
    let used_again = |subject: &str, why: &str| {
        refusal(FailureClass::UncoveredCell, subject, "ITEM_ID_REUSED", why)
    };
    violations.extend(found.returning.iter().map(|(source, items)| {
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        let why = format!(
            "the source `{source}` was dropped and is back. When its items are the same ones come back, one call says so: `canon items replace --source {} --back`; an item that is another one gets another id. The ids that were gone and are on items again: {}",
            quote(source),
            ids.join(", ")
        );
        used_again(source, &why)
    }));
    violations.extend(found.reused.iter().map(|item| {
        let why = format!(
            "`{}` was gone and is on an item again, and an id is never another item's. When it is the same item come back, say so once: `canon items replace {id} --same {id}`; else give the new item another id",
            item.id,
            id = quote(&item.id)
        );
        used_again(&item.id, &why)
    }));
    violations
}

/// The milestones of `before` and the items each named that it names no more, also not under the id the item has now.
fn unnamed(before: &Value, now: &Value, lines: &Lines) -> Vec<String> {
    fn named(roadmap: &Value) -> impl Iterator<Item = (&str, impl Iterator<Item = &str>)> {
        let milestones = roadmap["milestones"].as_array().into_iter().flatten();
        milestones.filter_map(|milestone| {
            let items = milestone["links"]["items"].as_array();
            Some((
                milestone["id"].as_str()?,
                items.into_iter().flatten().filter_map(Value::as_str),
            ))
        })
    }
    let now: HashMap<&str, HashSet<&str>> = named(now)
        .map(|(milestone, items)| (milestone, items.collect()))
        .collect();
    let mut unnamed = Vec::new();
    for (milestone, items) in named(before) {
        let still = now.get(milestone);
        let names = |id: &str| still.is_some_and(|still| still.contains(id));
        for item in items.filter(|item| !names(item)) {
            let followed = match lines.fate(item) {
                Fate::Same(to) | Fate::Became(to) => names(&to),
                Fate::Split(parts) => parts.iter().all(|part| names(part)),
                _ => false,
            };
            if !followed {
                unnamed.push(format!("{milestone}: {item}"));
            }
        }
    }
    unnamed
}

/// Reads the files of one side of a range.
struct Texts<'a> {
    repo: &'a Path,
    objects: CatFile,
}

impl Texts<'_> {
    /// The text of `path` at `commit`, or in the working tree; `None` when it is not there.
    fn read(&mut self, commit: Option<&str>, path: &str) -> Result<Option<String>, CliError> {
        let read = match commit {
            Some(commit) => self
                .objects
                .read(&format!("{commit}:./{path}"))
                .and_then(|object| {
                    object
                        .map(|(_, bytes)| {
                            String::from_utf8(bytes).map_err(|error| {
                                std::io::Error::new(std::io::ErrorKind::InvalidData, error)
                            })
                        })
                        .transpose()
                }),
            None => match crate::git_rev::read_text(self.repo, path) {
                Ok(text) => Ok(Some(text)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            },
        };
        read.map_err(|error| crate::change_read::read_failed(path, &error))
    }
}

/// The milestones that name an item no more, when the repository has a roadmap where the range begins. It refuses nothing,
/// so a roadmap that does not read costs this notice and says so; what is wrong with it is for `canon roadmap check`.
fn milestone_notice(sides: &Sides, texts: &mut Texts<'_>) -> Option<Notice> {
    let Ok(section) = crate::roadmap::load_effective_roadmap_section(texts.repo) else {
        return None;
    };
    let path = crate::roadmap::normalize_rel_str(&section.unwrap_or_default().path);
    let mut roadmap = |commit: Option<&str>| -> Result<Option<Value>, String> {
        let text = texts
            .read(commit, &path)
            .map_err(|error| error.message().to_string())?;
        text.map(|text| serde_json::from_str(&text).map_err(|error| format!("{path}: {error}")))
            .transpose()
    };
    let sides_read = roadmap(Some(&sides.base_commit)).and_then(|before| {
        let Some(before) = before else {
            return Ok(None);
        };
        let now = roadmap(sides.head_commit.as_deref())?;
        Ok(Some((before, now.unwrap_or_default())))
    });
    let (kind, message, items) = match sides_read {
        Ok(None) => return None,
        Ok(Some((before, now))) => {
            let items = unnamed(&before, &now, &sides.lines);
            if items.is_empty() {
                return None;
            }
            let message = format!(
                "{} item(s) a milestone named it names no more — not failing the gate",
                items.len()
            );
            ("milestone_items", message, items)
        }
        Err(why) => (
            "items_not_compared",
            "the items the milestones name were not compared: the roadmap does not read — not failing the gate".into(),
            vec![why],
        ),
    };
    Some(Notice {
        kind,
        message,
        shown: items.clone(),
        items,
    })
}

/// A heading of a base file that is an item: its line, from 0.
struct Section<'a> {
    line: usize,
    id: &'a str,
    stayed: bool,
}

/// What a list item or a task of one begins with.
fn after_marker(line: &str) -> Option<&str> {
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = if digits > 0 {
        line[digits..]
            .strip_prefix(". ")
            .or_else(|| line[digits..].strip_prefix(") "))?
    } else {
        ["- ", "* ", "+ "]
            .iter()
            .find_map(|marker| line.strip_prefix(marker))?
    };
    let task = ["[ ] ", "[x] ", "[X] "];
    Some(
        task.iter()
            .find_map(|mark| rest.strip_prefix(mark))
            .unwrap_or(rest),
    )
}

/// The sentences of a paragraph.
fn sentences(paragraph: &str) -> impl Iterator<Item = &str> {
    let mut chars = paragraph.char_indices().peekable();
    let mut from = 0;
    std::iter::from_fn(move || {
        while let Some((at, c)) = chars.next() {
            let ends = c == '\u{3002}'
                || matches!(c, '.' | '!' | '?')
                    && chars.peek().is_none_or(|(_, next)| next.is_whitespace());
            if ends {
                let sentence = paragraph[from..at + c.len_utf8()].trim();
                from = at + c.len_utf8();
                return Some(sentence);
            }
        }
        let rest = paragraph[from..].trim();
        from = paragraph.len();
        (!rest.is_empty()).then_some(rest)
    })
}

/// The sentences and table rows of a markdown text, each with the line its paragraph or row begins on. Headings, fenced
/// blocks and HTML comments hold none.
fn units(text: &str) -> Vec<(usize, String)> {
    fn close(open: &mut (usize, String), units: &mut Vec<(usize, String)>) {
        units.extend(sentences(&open.1).map(|sentence| (open.0, sentence.to_string())));
        open.1.clear();
    }
    let mut units = Vec::new();
    let mut open = (0, String::new());
    for (at, line) in canon_ingest::markdown::text_lines(text) {
        let mut line = line.trim();
        while let Some(quoted) = line.strip_prefix('>') {
            line = quoted.trim_start();
        }
        // a blank line, a rule, the line under a table's head, and a heading hold no sentence and end a paragraph
        let is_none = line.chars().all(|c| "-=*_|: ".contains(c))
            || line.starts_with('#') && line.trim_start_matches('#').starts_with([' ', '\t']);
        let is_row = line.starts_with('|');
        let item = after_marker(line);
        if is_none || is_row || item.is_some() {
            close(&mut open, &mut units);
        }
        if is_none {
            continue;
        }
        if is_row {
            units.push((at, line.to_string()));
            continue;
        }
        if open.1.is_empty() {
            open.0 = at;
        } else {
            open.1.push(' ');
        }
        open.1.push_str(item.unwrap_or(line));
    }
    close(&mut open, &mut units);
    units
}

/// Where the tag or comment that begins `text` ends, when it is a well-formed one: a name, then attributes that have a
/// quoted value. A `<` of any other kind is a word of the sentence.
fn tag_end(text: &str) -> Option<usize> {
    if let Some(comment) = text.strip_prefix("<!--") {
        return comment.find("-->").map(|at| at + 6);
    }
    let is_name = |c: char| c.is_ascii_alphanumeric() || "-_:.".contains(c);
    let after = text.strip_prefix('<')?;
    let closes = after.strip_prefix('/');
    let mut rest = closes.unwrap_or(after);
    if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    rest = rest.trim_start_matches(is_name);
    loop {
        let next = rest.trim_start();
        let end = match closes {
            Some(_) => next.strip_prefix('>'),
            None => next.strip_prefix("/>").or_else(|| next.strip_prefix('>')),
        };
        if let Some(after) = end {
            return Some(text.len() - after.len() - 1);
        }
        // an attribute stands apart from what is before it
        if closes.is_some() || next.len() == rest.len() {
            return None;
        }
        let value = next.trim_start_matches(is_name);
        if value.len() == next.len() {
            return None;
        }
        let value = value.trim_start().strip_prefix('=')?.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest = value[1..].split_once(quote)?.1;
    }
}

/// Where the `==` that closes a highlight stands in `after`, which follows the one that opens it.
fn highlight_end(after: &str) -> Option<usize> {
    if after.starts_with(char::is_whitespace) {
        return None;
    }
    let mut pairs = after.match_indices("==");
    pairs
        .find(|(at, _)| *at > 0 && !after[..*at].ends_with(char::is_whitespace))
        .map(|(at, _)| at)
}

/// `unit` without white space and markup: the address of a link, an `{#id}`, a tag, and the marks of emphasis, highlight
/// and code. What stands in code is kept as written, and so is a `<`, `>` or `=` of the sentence.
fn bare(unit: &str) -> String {
    let mut bare = String::with_capacity(unit.len());
    let mut rest = unit;
    let mut before = ' ';
    let mut in_code = false;
    // how much of the unit is left where the open highlight closes
    let mut highlight: Option<usize> = None;
    while let Some(c) = rest.chars().next() {
        let skipped = if in_code {
            None
        } else if rest.starts_with("](") {
            rest.find(')').map(|end| end + 1)
        } else if rest.starts_with("{#") {
            rest.find('}').map(|end| end + 1)
        } else if c == '<' {
            tag_end(rest).map(|end| end + 1)
        } else if highlight == Some(rest.len()) {
            highlight = None;
            Some(2)
        } else if highlight.is_none() && rest.starts_with("==") && !before.is_ascii_alphanumeric() {
            highlight_end(&rest[2..]).map(|end| {
                highlight = Some(rest.len() - 2 - end);
                2
            })
        } else {
            None
        };
        if let Some(skipped) = skipped {
            before = ' ';
            rest = &rest[skipped..];
            continue;
        }
        in_code ^= c == '`';
        if !c.is_whitespace() && !"*_`~#[]\\".contains(c) {
            bare.push(c);
        }
        before = c;
        rest = &rest[c.len_utf8()..];
    }
    let end = bare.trim_end_matches(['.', '!', '?', '\u{3002}']).len();
    bare.truncate(end);
    bare
}

/// Those of `missing` that are nowhere in `text`, found in one pass over it however many they are.
fn nowhere<'m>(missing: HashSet<&'m str>, text: &str) -> HashSet<&'m str> {
    const KEY: usize = 12;
    let mut by_start: HashMap<&[u8], Vec<&str>> = HashMap::new();
    let mut nowhere = HashSet::new();
    for unit in missing {
        if unit.len() >= KEY {
            by_start
                .entry(&unit.as_bytes()[..KEY])
                .or_default()
                .push(unit);
        } else if !text.contains(unit) {
            nowhere.insert(unit);
        }
    }
    if !by_start.is_empty() {
        let text = text.as_bytes();
        for (at, start) in text.windows(KEY).enumerate() {
            if let Some(units) = by_start.get_mut(start) {
                units.retain(|unit| !text[at..].starts_with(unit.as_bytes()));
            }
        }
    }
    nowhere.extend(by_start.into_values().flatten());
    nowhere
}

/// The bare units of the files of the head: each string of a JSON file, and the units of any other.
fn held(files: &[(bool, String)]) -> HashSet<String> {
    fn strings(value: &Value, held: &mut HashSet<String>) {
        match value {
            Value::String(text) => held.extend(units(text).iter().map(|(_, unit)| bare(unit))),
            Value::Array(values) => {
                for value in values {
                    strings(value, held);
                }
            }
            Value::Object(members) => {
                for value in members.values() {
                    strings(value, held);
                }
            }
            _ => {}
        }
    }
    let mut held = HashSet::new();
    for (is_json, text) in files {
        if *is_json {
            strings(&serde_json::from_str(text).unwrap_or_default(), &mut held);
        } else {
            held.extend(units(text).iter().map(|(_, unit)| bare(unit)));
        }
    }
    held
}

/// What the sections that stayed have lost.
#[derive(Default)]
struct Lost<'a> {
    /// The sections that lost more than a tenth of their sentences and table rows, each with what it lost.
    listed: Vec<(&'a str, Vec<String>)>,
    /// What the other sections lost, a tenth of theirs or less, and how many they are.
    unlisted: usize,
    unlisted_sections: usize,
}

/// Of each section that stayed, the sentences and table rows of the base that no file of the head has, in the order of the
/// base. `base` is each file with its sections, `head` each file and whether it is JSON.
fn lost<'a>(base: &[(String, Vec<Section<'a>>)], head: &[(bool, String)]) -> Lost<'a> {
    let held = held(head);
    // each unit of a section that stayed that is no unit of the head, with its bare form
    let mut missing: Vec<(&'a str, String, String)> = Vec::new();
    // how many sentences and rows each of these sections has
    let mut all: HashMap<&str, usize> = HashMap::new();
    for (text, sections) in base {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let items: HashMap<usize, &Section<'a>> = sections
            .iter()
            .map(|section| (section.line, section))
            .collect();
        // from each heading on, the innermost item: the heading itself, or the item around it
        let mut around: Vec<(usize, &Section<'a>)> = Vec::new();
        let mut from: Vec<(usize, Option<&Section<'a>>)> = Vec::new();
        for heading in crate::brief_refs::headings_of(text) {
            around.retain(|(level, _)| *level < heading.level);
            if let Some(section) = items.get(&heading.line).copied() {
                around.push((heading.level, section));
            }
            from.push((heading.line, around.last().map(|(_, section)| *section)));
        }
        for (line, unit) in units(text) {
            let at = from.partition_point(|(heading, _)| *heading <= line);
            let section = at.checked_sub(1).and_then(|at| from[at].1);
            let Some(section) = section.filter(|section| section.stayed) else {
                continue;
            };
            let bare = bare(&unit);
            if bare.is_empty() {
                continue;
            }
            *all.entry(section.id).or_default() += 1;
            if !held.contains(&bare) {
                missing.push((section.id, unit, bare));
            }
        }
    }
    if missing.is_empty() {
        return Lost::default();
    }
    // a unit can stand inside a longer one, in another section or another file
    let whole: Vec<&str> = held.iter().map(String::as_str).collect();
    let whole = whole.join("\n");
    let gone = nowhere(
        missing.iter().map(|(_, _, bare)| bare.as_str()).collect(),
        &whole,
    );
    // by section: one goes on after a section inside it
    let mut of_section: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    for (id, unit, bare) in &missing {
        if !gone.contains(bare.as_str()) {
            continue;
        }
        let at = *at.entry(*id).or_insert_with(|| {
            of_section.push((*id, Vec::new()));
            of_section.len() - 1
        });
        of_section[at].1.push(unit);
    }
    let mut lost = Lost::default();
    for (id, units) in of_section {
        if units.len() * 10 > all[id] {
            let units = units.iter();
            let units = units.map(|unit| unit.split_whitespace().collect::<Vec<_>>().join(" "));
            lost.listed.push((id, units.collect()));
        } else {
            lost.unlisted += units.len();
            lost.unlisted_sections += 1;
        }
    }
    lost
}

/// The words the sections that stayed have lost: sections under the id they had, or under the one a line or a mark gives
/// them, or with one place at the head.
fn text_notice(
    sides: &Sides,
    found: &Compared<'_>,
    texts: &mut Texts<'_>,
) -> Result<Option<Notice>, CliError> {
    let apart = sides.apart();
    let is: HashSet<&str> = compared(&sides.head, &apart)
        .map(|item| item.id.as_str())
        .collect();
    let placed: HashSet<&str> = found
        .unsaid
        .iter()
        .filter(|unsaid| unsaid.place.is_some())
        .map(|unsaid| unsaid.item.id.as_str())
        .collect();
    let stayed = |id: &str| {
        is.contains(id)
            || placed.contains(id)
            || matches!(
                sides.lines.fate(id),
                Fate::Same(_) | Fate::Became(_) | Fate::Split(_)
            )
    };
    let mut files: BTreeMap<&str, Vec<Section<'_>>> = BTreeMap::new();
    for item in compared(&sides.base, &apart) {
        let (Some(path), Some(line)) = (&item.path, item.line) else {
            continue;
        };
        files.entry(path).or_default().push(Section {
            line: line - 1,
            id: &item.id,
            stayed: stayed(&item.id),
        });
    }
    let head_files: BTreeMap<&str, bool> = compared(&sides.head, &apart)
        .filter_map(|item| Some((item.path.as_deref()?, item.pointer.is_some())))
        .collect();
    let head_commit = sides.head_commit.as_deref();
    let mut head: HashMap<&str, String> = HashMap::new();
    for path in head_files.keys() {
        if let Some(text) = texts.read(head_commit, path)? {
            head.insert(*path, text);
        }
    }
    let mut base = Vec::new();
    for (path, sections) in files {
        if !sections.iter().any(|section| section.stayed) {
            continue;
        }
        let Some(text) = texts.read(Some(&sides.base_commit), path)? else {
            continue;
        };
        // a file that is as it was has lost nothing
        if head.get(path) != Some(&text) {
            base.push((text, sections));
        }
    }
    if base.is_empty() {
        return Ok(None);
    }
    let head: Vec<(bool, String)> = head
        .into_iter()
        .map(|(path, text)| (head_files[path], text))
        .collect();
    let lost = lost(&base, &head);
    if lost.listed.is_empty() && lost.unlisted == 0 {
        return Ok(None);
    }
    let mut items = Vec::new();
    let mut shown = Vec::new();
    for (id, units) in &lost.listed {
        items.extend(units.iter().map(|unit| format!("{id}: {unit}")));
        shown.push(format!("{id}: {} gone", units.len()));
        shown.extend(units.iter().take(3).map(|unit| format!("  {unit}")));
    }
    let mut message = format!(
        "{} sentence(s) or table row(s) of {} section(s) that stayed and lost more than a tenth of theirs are in no item file any more",
        items.len(),
        lost.listed.len()
    );
    if lost.unlisted > 0 {
        message.push_str(&format!(
            "; not listed: {} of {} section(s) that lost a tenth or less",
            lost.unlisted, lost.unlisted_sections
        ));
    }
    message.push_str(" — not failing the gate");
    Ok(Some(Notice {
        kind: "item_text_lost",
        message,
        items,
        shown,
    }))
}

/// What `canon gate check --diff <range>` says of the items: the ids gone with no word and the ids used again fail it, and
/// the rest is told.
///
/// # Errors
/// A commit of the range, the lines or a file of one side cannot be read.
pub(crate) fn judge(repo: &Path, range: &str) -> Result<Judged, CliError> {
    let mut judged = Judged::default();
    let sides = match Sides::read(repo, range)? {
        Range::Compare(sides) => sides,
        Range::Nothing => return Ok(judged),
        Range::NoBase(error) => {
            judged.notices.push(Notice {
                kind: "items_not_compared",
                message: "the items were not compared: the settings of the base do not read — not failing the gate".into(),
                items: vec![error.message().to_string()],
                shown: vec![error.message().to_string()],
            });
            return Ok(judged);
        }
    };
    let apart = sides.apart();
    let found = compare(&sides.base, &sides.head, &sides.lines, &apart);
    judged.violations = refusals(&sides, &found);
    let gone = found.said + found.unsaid.len();
    if found.kept + gone > 0 {
        let mut message = format!(
            "{} item(s) of the base kept their id and count as the same",
            found.kept
        );
        if gone > 0 {
            message.push_str(&format!(
                "; {gone} gone, {} of them with a word about where",
                found.said
            ));
        }
        judged.notices.push(Notice {
            kind: "items_compared",
            message,
            items: Vec::new(),
            shown: Vec::new(),
        });
    }
    if !sides.unread.is_empty() {
        let items: Vec<String> = sides
            .unread
            .iter()
            .map(|left| format!("{}: {}", left.source, left.error.message()))
            .collect();
        judged.notices.push(Notice {
            kind: "items_not_compared",
            message: format!(
                "{} source(s) of items do not read at the base and were not compared — not failing the gate",
                items.len()
            ),
            shown: items.clone(),
            items,
        });
    }
    let objects = CatFile::spawn(repo)
        .map_err(|error| crate::read_cause::repo_error(format!("git cannot be run: {error}")))?;
    let mut texts = Texts { repo, objects };
    judged.notices.extend(milestone_notice(&sides, &mut texts));
    judged
        .notices
        .extend(text_notice(&sides, &found, &mut texts)?);
    Ok(judged)
}

/// A `same` line `items replace --moved` or `--back` writes, or would write.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MovedItem {
    pub item: String,
    /// The item it is at the end of the range; itself when it came back.
    pub to: String,
    /// The id of the line's record; absent with `--dry-run`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// What `items replace --moved` or `--back` did.
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemMovedReport {
    /// Whether nothing was written because of `--dry-run`.
    pub dry_run: bool,
    /// The lines: a section that has exactly one place at the end of the range, or an item of a source that came back.
    pub moved: Vec<MovedItem>,
    /// The other items the range takes away with no word, which their author says.
    pub left: Vec<String>,
    /// The sources that do not read at the base, whose items were not compared.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_compared: Vec<String>,
}

impl Report for ItemMovedReport {}

/// One call that writes a line for each of several items. Each line has its id from the key and its item, so that a repeat
/// finds the lines the first call left and answers them. A dry run writes none and gives no id.
struct Each<'a> {
    call: Call<'a>,
    /// Whether a line was written by this run.
    wrote: bool,
}

impl<'a> Each<'a> {
    fn begin(args: &'a ItemReplaceArgs, asked: Value) -> Result<Each<'a>, CliError> {
        let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
        call.dry_run = args.dry.dry_run;
        Ok(Each { call, wrote: false })
    }

    /// The line an earlier call with the same key left for `item`, as it is answered again.
    fn kept(&mut self, item: &str) -> Result<Option<MovedItem>, CliError> {
        if self.call.dry_run {
            return Ok(None);
        }
        self.call.about(item);
        Ok(self.call.kept()?.map(|line| MovedItem {
            item: item.to_string(),
            to: line.content.leads_to().first().cloned().unwrap_or_default(),
            id: Some(line.event_id.to_string()),
        }))
    }

    /// Writes `same item to`.
    fn same(&mut self, item: &str, to: &str) -> Result<MovedItem, CliError> {
        self.call.about(item);
        let line = ItemContent::Same {
            item: item.to_string(),
            to: to.to_string(),
        };
        let (event, new) = self.call.record(|_| Ok(line))?;
        self.wrote |= new;
        Ok(MovedItem {
            item: item.to_string(),
            to: to.to_string(),
            id: (!self.call.dry_run).then(|| event.event_id.to_string()),
        })
    }
}

fn moved(args: &ItemReplaceArgs) -> Result<(ItemMovedReport, bool), CliError> {
    let repo = resolve_repo_root(&args.repo);
    let range = args.diff.as_deref().unwrap_or_default();
    let mut report = ItemMovedReport {
        dry_run: args.dry.dry_run,
        ..ItemMovedReport::default()
    };
    let sides = match Sides::read(&repo, range)? {
        Range::Compare(sides) => sides,
        Range::Nothing => return Ok((report, false)),
        Range::NoBase(error) => return Err(error),
    };
    if let Some(left) = sides.broken.first() {
        return Err(crate::cli_error::with_message(
            &left.error,
            format!(
                "the items of `{}` cannot be compared, so nothing was written: {}",
                left.source,
                left.error.message()
            ),
        ));
    }
    report.not_compared = sides
        .unread
        .iter()
        .map(|left| left.source.clone())
        .collect();
    let apart = sides.apart();
    let found = compare(&sides.base, &sides.head, &sides.lines, &apart);
    let asked = serde_json::json!({"call": "items replace --moved", "diff": range});
    let mut each = Each::begin(args, asked)?;
    // what an earlier call with this key wrote is answered again: those items are said of by now
    let is: HashSet<&str> = compared(&sides.head, &apart)
        .map(|item| item.id.as_str())
        .collect();
    let was: HashSet<&str> = compared(&sides.base, &apart)
        .map(|item| item.id.as_str())
        .collect();
    // the ids that came back first, as they were written
    let back = compared(&sides.head, &apart).filter(|item| !was.contains(item.id.as_str()));
    let gone = compared(&sides.base, &apart).filter(|item| !is.contains(item.id.as_str()));
    for item in back.chain(gone) {
        report.moved.extend(each.kept(&item.id)?);
    }
    // on a server a repeat is of a call that wrote all it had to, or nothing
    let is_repeat = each.call.place.repeat;
    let answered: HashSet<String> = report
        .moved
        .iter()
        .map(|moved| moved.item.clone())
        .collect();
    for Unsaid { item, place, .. } in found.unsaid {
        if answered.contains(&item.id) {
            continue;
        }
        let Some(to) = place.filter(|to| !is_repeat && each.call.is_item(&to.id)) else {
            report.left.push(item.id.clone());
            continue;
        };
        // the lines lead from there back to this id: the old id is said to be back before anything goes to it
        if sides.lines.leads(&to.id, &item.id) && !answered.contains(&to.id) {
            report.moved.push(each.same(&to.id, &to.id)?);
        }
        report.moved.push(each.same(&item.id, &to.id)?);
    }
    Ok((report, each.wrote))
}

/// `items replace --source <id> --back`: a `same` line of each item that is there of a source a line dropped, to itself.
fn back(args: &ItemReplaceArgs) -> Result<(ItemMovedReport, bool), CliError> {
    let source = args.source.as_deref().unwrap_or_default();
    let asked = serde_json::json!({"call": "items replace --back", "source": source});
    let mut each = Each::begin(args, asked)?;
    let call = &each.call;
    if let Some(left) = call.left_out.iter().find(|left| left.source == source) {
        return Err(crate::cli_error::with_message(
            &left.error,
            format!(
                "the items of `{source}` do not read, so nothing was written: {}",
                left.error.message()
            ),
        ));
    }
    let items: Vec<String> = call
        .items
        .items
        .iter()
        .filter(|item| item.source == source)
        .map(|item| item.id.clone())
        .collect();
    if items.is_empty() {
        return Err(super::say::conflict(
            "/source",
            format!("the source `{source}` is not back: no item of it is in the design"),
            "put the source back into `items.sources` in canon.yaml and its files into the design first; `canon items list` shows the items there are",
        ));
    }
    let mut report = ItemMovedReport {
        dry_run: args.dry.dry_run,
        ..ItemMovedReport::default()
    };
    for item in &items {
        if let Some(kept) = each.kept(item)? {
            report.moved.push(kept);
            continue;
        }
        // the last that says where it went, when that is that its source was dropped
        let is_dropped = each
            .call
            .lines
            .of(item)
            .filter(|line| is_way(&line.content))
            .last()
            .is_some_and(|line| matches!(line.content, ItemContent::SourceDropped { .. }));
        if is_dropped && !each.call.place.repeat {
            report.moved.push(each.same(item, item)?);
        }
    }
    let wrote = each.wrote;
    Ok((report, wrote))
}

fn say(report: &ItemMovedReport) {
    let is = if report.dry_run { "would be" } else { "is" };
    for moved in &report.moved {
        if moved.item == moved.to {
            crate::say!(false, "{}: it {is} back", moved.item);
        } else {
            crate::say!(false, "{}: it {is} {} now", moved.item, moved.to);
        }
    }
    for item in &report.left {
        crate::say!(false, "left to say: {item}");
    }
    for source in &report.not_compared {
        crate::say!(
            false,
            "not compared, it does not read at the base: {source}"
        );
    }
    if report.moved.is_empty() && report.left.is_empty() {
        crate::say!(false, "nothing was left to say");
    }
}

pub(crate) fn run_moved(args: &ItemReplaceArgs) -> u8 {
    act::emit("canon items replace", args.json, moved(args), say)
}

pub(crate) fn run_back(args: &ItemReplaceArgs) -> u8 {
    act::emit("canon items replace", args.json, back(args), say)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::works::items::Source;

    /// An item as `<source>#<name>` at `path`: a section when `title` is given, else an entry of a list.
    fn item(id: &str, path: &str, title: Option<&str>) -> Item {
        Item {
            id: id.into(),
            source: id.split('#').next().unwrap().into(),
            title: title.unwrap_or(id).into(),
            above: Vec::new(),
            path: Some(path.into()),
            line: title.map(|_| 1),
            pointer: title.is_none().then(|| "/0".into()),
        }
    }

    fn section(id: &str, path: &str) -> Item {
        let name = id.rsplit(['#', '/']).next().unwrap();
        item(id, path, Some(name))
    }

    fn items(sources: &[&str], items: Vec<Item>) -> Items {
        Items {
            sources: sources
                .iter()
                .map(|id| Source {
                    id: id.to_string(),
                    kind: SourceKind::Headings,
                    items: 0,
                    headings_without_id: None,
                    retired: None,
                })
                .collect(),
            items,
            ..Items::default()
        }
    }

    fn retiring(mut items: Items, ids: &[&str]) -> Items {
        items.retired = ids.iter().map(|id| (id.to_string(), Vec::new())).collect();
        items
    }

    /// The lines in the order they were written, each numbered after all before it.
    fn lines(contents: &[Value]) -> Lines {
        let mut lines = Lines::default();
        for (n, content) in contents.iter().enumerate() {
            let mut event = json!({
                "schema": 1, "kind": "item_event", "at": format!("2026-12-26T10:{n:02}:00Z"),
                "actor": {"agent_id": "ada"}, "event_id": ulid::Ulid::new().to_string(), "seq": n + 1
            });
            let members = content.as_object().unwrap().clone();
            event.as_object_mut().unwrap().extend(members);
            lines = lines.with(serde_json::from_value(event).unwrap());
        }
        lines
    }

    fn same(item: &str, to: &str) -> Value {
        json!({"event": "same", "item": item, "to": to})
    }

    fn dropped(item: &str) -> Value {
        json!({"event": "dropped", "item": item, "decision": "#1", "by": []})
    }

    fn source_dropped() -> Value {
        json!({"event": "source_dropped", "source": "d", "decision": "#1"})
    }

    fn unsaid<'a>(found: &Compared<'a>) -> Vec<(&'a str, Option<&'a str>)> {
        let unsaid = found.unsaid.iter();
        unsaid
            .map(|u| (u.item.id.as_str(), u.place.map(|to| to.id.as_str())))
            .collect()
    }

    fn reused<'a>(found: &Compared<'a>) -> Vec<&'a str> {
        found.reused.iter().map(|item| item.id.as_str()).collect()
    }

    fn of(base: &Items, head: &Items, said: &[Value]) -> (Vec<String>, Vec<String>) {
        let found = compare(base, head, &lines(said), &HashSet::new());
        (
            found.unsaid.iter().map(|u| u.item.id.clone()).collect(),
            found.reused.iter().map(|item| item.id.clone()).collect(),
        )
    }

    fn d(ids: &[&str]) -> Items {
        items(&["d"], ids.iter().map(|id| section(id, "a.md")).collect())
    }

    #[test]
    fn a_gone_id_needs_a_line_or_a_mark_and_the_kept_ones_are_counted() {
        let base = d(&["d#a", "d#b", "d#c", "d#kept"]);
        let head = retiring(d(&["d#kept", "d#new"]), &["d#c"]);
        let found = compare(&base, &head, &lines(&[dropped("d#b")]), &HashSet::new());
        assert_eq!((found.kept, found.said), (1, 2));
        assert_eq!(unsaid(&found), [("d#a", None)]);
        assert_eq!(reused(&found), [""; 0]);
        // a line about something else than where it went says nothing
        let note = json!({"event": "note", "item": "d#a", "reason": "why"});
        assert_eq!(of(&base, &head, &[note, dropped("d#b")]).0, ["d#a"]);
    }

    #[test]
    fn an_id_that_came_back_and_is_gone_again_needs_a_new_line() {
        let base = d(&["d#a"]);
        let head = d(&[]);
        let old = [same("d#a", "d#b"), same("d#a", "d#a")];
        assert_eq!(of(&base, &head, &old).0, ["d#a"]);
        let again = [old[0].clone(), old[1].clone(), dropped("d#a")];
        assert_eq!(of(&base, &head, &again).0, [""; 0]);
        // a split that kept the id does not say where it went after
        let split = json!({"event": "split", "item": "d#a", "to": ["d#a", "d#b"]});
        assert_eq!(of(&base, &head, &[split]).0, ["d#a"]);
        // a mark the base had while the item stood there is as old as the line that brought it back
        let base = retiring(base, &["d#a"]);
        let head = retiring(head, &["d#a"]);
        assert_eq!(of(&base, &head, &old).0, ["d#a"]);
        assert_eq!(of(&base, &head, &[]).0, [""; 0]);
    }

    #[test]
    fn an_id_that_was_gone_is_refused_on_another_item_until_it_is_said_to_be_back() {
        let base = d(&[]);
        let head = d(&["d#a"]);
        assert_eq!(of(&base, &head, &[dropped("d#a")]).1, ["d#a"]);
        assert_eq!(of(&base, &head, &[same("d#a", "d#b")]).1, ["d#a"]);
        let back = [dropped("d#a"), same("d#a", "d#a")];
        assert_eq!(of(&base, &head, &back).1, [""; 0]);
        // for that once: dropped again after it, it is refused again
        let again = [back[0].clone(), back[1].clone(), dropped("d#a")];
        assert_eq!(of(&base, &head, &again).1, ["d#a"]);
        // the same for an id a source has retired
        let base = retiring(base, &["d#a"]);
        assert_eq!(of(&base, &head, &[]).1, ["d#a"]);
        assert_eq!(of(&base, &head, &[same("d#a", "d#a")]).1, [""; 0]);
        // an id that stayed is no other item's, whatever a line says
        assert_eq!(of(&head, &head, &[dropped("d#a")]).1, [""; 0]);
    }

    #[test]
    fn a_line_that_drops_a_source_speaks_only_of_a_source_that_left() {
        let base = d(&["d#a", "d#b"]);
        let left = items(&[], Vec::new());
        let found = compare(&base, &left, &lines(&[source_dropped()]), &HashSet::new());
        assert_eq!((found.said, unsaid(&found)), (2, Vec::new()));
        assert_eq!(found.left.iter().collect::<Vec<_>>(), [&"d"]);
        assert_eq!(of(&base, &left, &[]).0, ["d#a", "d#b"]);
        // the source came back, and an item leaves it: the old line does not count
        assert_eq!(of(&base, &d(&["d#b"]), &[source_dropped()]).0, ["d#a"]);
        // it came back, as a line says, and leaves once more
        let back = [source_dropped(), same("d#b", "d#b")];
        assert_eq!(of(&base, &left, &back).0, ["d#a", "d#b"]);
        let again = [back[0].clone(), back[1].clone(), source_dropped()];
        assert_eq!(of(&base, &left, &again).0, [""; 0]);
        // a source that does not read on one side is passed over
        let apart = HashSet::from(["d"]);
        let found = compare(&base, &left, &Lines::default(), &apart);
        assert_eq!((found.kept, found.said, unsaid(&found)), (0, 0, Vec::new()));
    }

    #[test]
    fn a_section_has_a_place_only_when_it_is_exactly_one() {
        let base = items(
            &["d"],
            vec![
                section("d#login", "a.md"),
                section("d#a.md/twice", "a.md"),
                section("d#b.md/twice", "b.md"),
                section("d#gone.md/two", "gone.md"),
                item("d#entry", "list.json", None),
                section("d#renamed", "a.md"),
            ],
        );
        let head = items(
            &["d"],
            vec![
                // `ids: file` turned on: the same file under a new id, before the one in another file
                section("d#a.md/login", "a.md"),
                section("d#z.md/login", "z.md"),
                // two gone sections would go to one place
                section("d#c.md/twice", "c.md"),
                // two places
                section("d#c.md/two", "c.md"),
                section("d#e.md/two", "e.md"),
                item("d#e.md/entry", "list.json", None),
                item("d#a.md/renamed", "a.md", Some("Other")),
            ],
        );
        let found = compare(&base, &head, &Lines::default(), &HashSet::new());
        assert_eq!(
            unsaid(&found),
            [
                ("d#login", Some("d#a.md/login")),
                ("d#a.md/twice", None),
                ("d#b.md/twice", None),
                ("d#gone.md/two", None),
                ("d#entry", None),
                ("d#renamed", None),
            ]
        );
    }

    fn lost_of(base: &str, head: &[&str]) -> Vec<(String, Vec<String>)> {
        let headings = crate::brief_refs::headings_of(base);
        let sections: Vec<(usize, String)> = headings
            .iter()
            .filter_map(|h| Some((h.line, h.id.clone()?)))
            .collect();
        let sections = sections
            .iter()
            .map(|(line, id)| Section {
                line: *line,
                id,
                stayed: id != "dropped",
            })
            .collect();
        let head: Vec<(bool, String)> = head
            .iter()
            .map(|text| (text.starts_with('{'), text.to_string()))
            .collect();
        lost(&[(base.to_string(), sections)], &head)
            .listed
            .into_iter()
            .map(|(id, units)| (id.to_string(), units))
            .collect()
    }

    #[test]
    fn a_sentence_or_a_row_that_is_in_no_file_of_the_head_is_lost() {
        let base = "# Login {#login}\n\nA code is **sent** by [mail](../a.md). The code lasts ten minutes. It is\nused once.\n\n\
            | case | answer |\n|---|---|\n| late | refused |\n| twice | refused |\n\n```\nfenced is no sentence.\n```\n\n\
            ### Inside\n\n- The second try waits.\n\n## Dropped {#dropped}\n\nNobody counts this.\n";
        // rewrapped, other markup, another link, one sentence in another file, one inside a JSON string
        let head = "# Login {#login}\n\nA code is sent by\n[mail](b.md). It is used once.\n\n|case|answer|\n|-|-|\n| twice | refused |\n";
        let other = "## Elsewhere {#e}\n\nAt first: The second try waits, then not.\n";
        let json = r#"{"a": [{"note": "The code lasts ten minutes."}]}"#;
        assert_eq!(
            lost_of(base, &[head, other]),
            [(
                "login".to_string(),
                vec![
                    "The code lasts ten minutes.".to_string(),
                    "| late | refused |".to_string(),
                ]
            )]
        );
        assert_eq!(
            lost_of(base, &[head, other, json]),
            [("login".to_string(), vec!["| late | refused |".to_string()])]
        );
        assert!(lost_of(base, &[base]).is_empty());
    }

    #[test]
    fn a_word_that_ends_at_no_item_says_nothing() {
        let base = d(&["d#a"]);
        let head = d(&["d#c"]);
        let is_said = |said: &[Value]| of(&base, &head, said).0.is_empty();
        let split = json!({"event": "split", "item": "d#a", "to": ["d#c", "d#b"]});
        assert!(!is_said(&[same("d#a", "d#b")]));
        assert!(is_said(&[same("d#a", "d#b"), same("d#b", "d#c")]));
        assert!(is_said(&[same("d#a", "d#b"), dropped("d#b")]));
        assert!(!is_said(std::slice::from_ref(&split)));
        assert!(is_said(&[split, dropped("d#b")]));
        // a circle
        assert!(!is_said(&[same("d#a", "d#b"), same("d#b", "d#a")]));
        // a retired mark that names an id nobody has
        let marked = |to: &str| {
            let mut head = d(&["d#c"]);
            head.retired.insert("d#a".into(), vec![to.into()]);
            of(&base, &head, &[]).0.is_empty()
        };
        assert!(!marked("d#typo"));
        assert!(marked("d#c"));
    }

    #[test]
    fn no_place_where_the_section_also_stayed_or_in_another_source_that_did_not_leave() {
        let c = section("d#c.md/open", "c.md");
        let base = items(&["d"], vec![c.clone(), section("d#a.md/open", "a.md")]);
        let head = items(&["d"], vec![c, section("d#b.md/open", "b.md")]);
        let found = compare(&base, &head, &Lines::default(), &HashSet::new());
        assert_eq!(unsaid(&found), [("d#a.md/open", None)]);
        let base = items(&["d", "e"], vec![section("d#x", "a.md")]);
        let other = vec![section("e#x", "b.md")];
        let place = |sources: &[&str]| {
            let head = items(sources, other.clone());
            let found = compare(&base, &head, &Lines::default(), &HashSet::new());
            found.unsaid[0].place.is_some()
        };
        assert!(!place(&["d", "e"]));
        assert!(place(&["e"]));
    }

    #[test]
    fn only_well_formed_markup_is_no_part_of_a_sentence() {
        let differ = |one: &str, other: &str| bare(one) != bare(other);
        assert!(differ(
            "n<max tries and when m>0",
            "n<min tries and when m>0"
        ));
        assert!(differ("x >= 5", "x > 5"));
        assert!(differ("a == b", "a b"));
        assert!(differ("The list is `Vec<u8>`.", "The list is `Vec<u16>`."));
        assert!(!differ(
            "A ==**marked**== word<br/> <a href=\"x\">here</a> <!-- note -->.",
            "A marked word here"
        ));
    }
}
