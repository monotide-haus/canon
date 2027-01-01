//! `canon directives list` and `canon directives get`.

use std::collections::HashSet;

use canon_model::work_event::WorkState;
use canon_model::{DirectiveContent, DirectiveKind};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use super::read::{Read, read};
use super::rule::{Counted, DirectiveState, Judged, Known, Line, SettledInto, Work};
use crate::cli::directives::{DirectiveGetArgs, DirectiveListArgs};
use crate::cli_error::{CliError, CliErrorExt as _, refused};
use crate::context::resolve_repo_root;
use crate::items::ItemState;
use crate::paging::PageMeta;
use crate::reports::Report;
use crate::roadmap::count::Unread;

/// A work that names a directive, or that is about an item one is settled into.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveWork {
    pub id: String,
    /// The repository it was opened in; absent for the one the command works on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// The number it names, when that is the whole of the one asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directive: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Absent for one that came from another tool and that nobody described.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub state: WorkState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
}

/// The line a state stands on.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveSaid {
    /// The id of its record.
    pub id: String,
    /// The repository it was written in; absent for the one the command works on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// The number it is about, when that is the whole of the one asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directive: Option<String>,
    /// `settled`, `answered`, `nothing` or `open`.
    pub event: String,
    pub actor: String,
    pub at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What a settled item counts: itself, or one below it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveItem {
    pub id: String,
    pub state: ItemState,
    /// Absent for one that is not built, or that only a survey says is done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub built_at: Option<DateTime<Utc>>,
    /// The works its state stands on; `<owner/name>:<id>` in another repository.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub works: Vec<String>,
}

/// An item a directive is settled into.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveInto {
    pub item: String,
    /// The repository of the item; absent for the one the command works on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// What is built after this counts for the directive.
    pub since: DateTime<Utc>,
    /// Whether it, or something below it, was built since then.
    pub built_since: bool,
    /// The items that take the place of what is dropped of it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub instead: Vec<String>,
    /// It and all below it, one by one. `directives list` shows them only for a number without an `id`, which `directives get`
    /// cannot take.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counted: Option<Vec<DirectiveItem>>,
}

/// One of the things a directive asks for.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectivePart {
    pub directive: String,
    pub state: DirectiveState,
}

/// Merged PR evidence recorded for a directive.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveMerged {
    pub pr: u64,
    pub commit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub at: DateTime<Utc>,
}

/// Release tag evidence recorded for a directive (distinct from live deployment).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveReleased {
    pub tag: String,
    pub commit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub at: DateTime<Utc>,
}

/// One directive, its state and what that stands on.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveLine {
    /// The number as `directives get` takes it, with `/` written `~`; absent for one that `get` cannot take, because it holds a
    /// character an id cannot hold or because that id is another number. The line then shows all that `get` would.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub directive: String,
    pub state: DirectiveState,
    /// Provenance reference recorded when the directive was registered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<String>,
    /// Classification (`actionable` or `standing`) recorded when registered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directive_kind: Option<DirectiveKind>,
    /// Timestamp recorded when registered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered_at: Option<DateTime<Utc>>,
    /// Latest merged PR recorded for this directive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged: Option<DirectiveMerged>,
    /// Latest release tag recorded for this directive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released: Option<DirectiveReleased>,
    /// The line that decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<DirectiveSaid>,
    /// The works that decide: those that name it, or those that the items it is settled into owe their states to.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub works: Vec<DirectiveWork>,
    /// The other works that name it, or the whole of it: they finish nothing here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beside: Vec<DirectiveWork>,
    /// The items it is settled into.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub into: Vec<DirectiveInto>,
    /// The things it asks for that a work or a line names. Whether there are more is in its ledger.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<DirectivePart>,
    /// When something last happened to it; absent when nothing did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_at: Option<DateTime<Utc>>,
    /// How many of the things under the answer's `notRead` leave this state unsure; with one or more every state but `in_work`
    /// is `unknown`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_read_count: Option<usize>,
    /// How many repositories that the caller may not read name it. The state is then `unknown` as well.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_repositories: Option<usize>,
}

/// The `directives list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveListReport {
    /// In the order they were asked for, each once.
    pub directives: Vec<DirectiveLine>,
    /// Requested directive ids that are not registered in the repository, in the order asked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_found: Vec<String>,
    /// What could not be read, each thing once, whichever of the lines it concerns.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_read: Vec<Unread>,
    /// How many private works there are that the caller may not read; no state counts them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_not_counted: Option<usize>,
    /// The one repository that was read, where no server knows the others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_repository: Option<String>,
}

impl Report for DirectiveListReport {}

/// The `directives get` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveReport {
    pub directive: DirectiveLine,
    /// What could not be read, each thing once.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_read: Vec<Unread>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_not_counted: Option<usize>,
    /// The one repository that was read, where no server knows the others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_repository: Option<String>,
}

impl Report for DirectiveReport {}

/// Writes what was judged of the directive `number` for a reader in the repository `here`.
struct Writer<'w> {
    known: &'w Known,
    here: &'w str,
    number: &'w str,
    /// The number as an id, when it has one.
    id: Option<String>,
    /// Whether the counted items are shown one by one.
    whole: bool,
}

impl Writer<'_> {
    fn elsewhere(&self, repository: &str) -> Option<String> {
        (repository != self.here).then(|| repository.to_string())
    }

    fn other(&self, number: &str) -> Option<String> {
        (number != self.number).then(|| number.to_string())
    }

    fn work(&self, work: &Work, number: Option<&str>) -> DirectiveWork {
        DirectiveWork {
            id: work.id.clone(),
            repository: self.elsewhere(&work.repository),
            directive: number.and_then(|number| self.other(number)),
            title: work.title.clone(),
            kind: work.kind.clone(),
            state: work.state,
            ended_at: work.ended_at,
        }
    }

    fn said(&self, line: &Line) -> DirectiveSaid {
        let event = &line.event;
        let (decision, reason) = match &event.content {
            DirectiveContent::Registered { source_ref, .. } => (Some(source_ref.clone()), None),
            DirectiveContent::Settled { .. } => (None, None),
            DirectiveContent::Answered { decision } => (Some(decision.clone()), None),
            DirectiveContent::Done { evidence, .. } => (Some(evidence.clone()), None),
            DirectiveContent::Standing {
                enforced_by,
                reason,
            } => (Some(enforced_by.clone()), reason.clone()),
            DirectiveContent::Merged { pr, commit, .. } => {
                (Some(format!("#{pr} ({commit})")), None)
            }
            DirectiveContent::Released { tag, commit, .. } => {
                (Some(format!("{tag} ({commit})")), None)
            }
            DirectiveContent::Nothing { reason } | DirectiveContent::Open { reason } => {
                (None, Some(reason.clone()))
            }
            DirectiveContent::ExcludeWork { work, reason, .. } => {
                (Some(work.clone()), Some(reason.clone()))
            }
            DirectiveContent::LinkWork { work, reason, .. } => (Some(work.clone()), reason.clone()),
        };
        DirectiveSaid {
            id: event.event_id.to_string(),
            repository: self.elsewhere(&line.repository),
            directive: self.other(super::bare(&event.directive)),
            event: event.content.name().to_string(),
            actor: event.envelope.actor.agent_id.clone(),
            at: event.envelope.at,
            decision,
            reason,
        }
    }

    fn item(&self, counted: &Counted) -> DirectiveItem {
        DirectiveItem {
            id: counted.id.clone(),
            state: counted.state,
            built_at: counted.built_at,
            works: counted
                .works
                .iter()
                .map(|work| match self.elsewhere(&work.repository) {
                    Some(repository) => format!("{repository}:{}", work.id),
                    None => work.id.clone(),
                })
                .collect(),
        }
    }

    fn into(&self, into: &SettledInto<'_>) -> DirectiveInto {
        let mut instead: Vec<String> = Vec::new();
        for item in into.counted.iter().flat_map(|counted| &counted.instead) {
            if !instead.contains(item) {
                instead.push(item.clone());
            }
        }
        DirectiveInto {
            item: into.item.to_string(),
            repository: self.elsewhere(into.repository),
            since: into.since,
            built_since: into.is_built_since,
            instead,
            counted: self
                .whole
                .then(|| into.counted.iter().map(|held| self.item(held)).collect()),
        }
    }

    fn line(&self, judged: &Judged<'_>) -> DirectiveLine {
        let beside = judged.beside.iter();
        let parts = judged.parts.iter();
        let not_read = self.known.unread.len() + judged.not_read.len();
        let (registered_at, source_ref, directive_kind) =
            match self.known.registered_info(self.number) {
                Some((at, src, kind)) => (Some(at), Some(src.to_string()), Some(kind)),
                None => (None, None, None),
            };
        let merged = self.known.latest_merged(self.number).and_then(|line| {
            if let DirectiveContent::Merged {
                pr,
                commit,
                repository,
            } = &line.event.content
            {
                Some(DirectiveMerged {
                    pr: *pr,
                    commit: commit.clone(),
                    repository: repository.clone(),
                    at: line.event.envelope.at,
                })
            } else {
                None
            }
        });
        let released = self.known.latest_released(self.number).and_then(|line| {
            if let DirectiveContent::Released {
                tag,
                commit,
                repository,
            } = &line.event.content
            {
                Some(DirectiveReleased {
                    tag: tag.clone(),
                    commit: commit.clone(),
                    repository: repository.clone(),
                    at: line.event.envelope.at,
                })
            } else {
                None
            }
        });
        DirectiveLine {
            id: self.id.clone(),
            directive: self.number.to_string(),
            state: judged.state,
            source_ref,
            directive_kind,
            registered_at,
            merged,
            released,
            line: judged.line.map(|line| self.said(line)),
            works: judged
                .works
                .iter()
                .map(|work| self.work(work, None))
                .collect(),
            beside: beside
                .map(|(number, work)| self.work(work, Some(number)))
                .collect(),
            into: judged.into.iter().map(|item| self.into(item)).collect(),
            parts: parts
                .map(|(part, state)| DirectivePart {
                    directive: (*part).to_string(),
                    state: *state,
                })
                .collect(),
            moved_at: judged.moved_at,
            not_read_count: Some(not_read).filter(|count| *count > 0),
            closed_repositories: Some(judged.closed).filter(|closed| *closed > 0),
        }
    }
}

/// The id that `directives get` takes for `number`. None when there is none, or when a work or a line names another number that
/// is letter for letter this id.
fn id_in(known: &Known, number: &str) -> Option<String> {
    if number.contains('~') && super::is_id(number) && known.is_named(number) {
        return Some(number.to_string());
    }
    super::id_of(number).filter(|id| id == number || !known.is_named(id))
}

/// The lines of `numbers`, and what could not be read, each thing once. A line that nothing else shows in full is `whole` in any
/// case.
pub(crate) fn lines(
    read: &Read,
    numbers: &[&str],
    whole: bool,
) -> (Vec<DirectiveLine>, Vec<Unread>) {
    let known = &read.known;
    let mut not_read = known.unread.clone();
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    let mut lines = Vec::with_capacity(numbers.len());
    for number in numbers {
        let judged = known.judge(number);
        for unread in &judged.not_read {
            if seen.insert((&unread.name, &unread.reason)) {
                not_read.push((*unread).clone());
            }
        }
        let id = id_in(known, number);
        let writer = Writer {
            known,
            here: &read.here,
            number,
            whole: whole || id.is_none(),
            id,
        };
        lines.push(writer.line(&judged));
    }
    (lines, not_read)
}

fn list(args: &DirectiveListArgs) -> Result<(DirectiveListReport, PageMeta), CliError> {
    let page = args.page.page();
    crate::paging::resume("directives list", &page)?;
    let repo = resolve_repo_root(&args.repo);
    let wanted_kind: Option<DirectiveKind> = args.directive_kind.map(Into::into);
    let (read, owned_numbers, not_found, meta) = if args.directives.is_empty() {
        let initial = read(&repo, std::iter::empty())?;
        let all = initial.known.all_known_numbers();
        let filtered: Vec<String> = all
            .into_iter()
            .filter(|number| {
                let actual = initial
                    .known
                    .registered_info(number)
                    .map_or(DirectiveKind::Actionable, |(_, _, k)| k);
                if let Some(kind) = wanted_kind {
                    if actual != kind {
                        return false;
                    }
                } else if args.left && actual == DirectiveKind::Standing {
                    return false;
                }
                let state = initial.known.judge(number).state;
                args.directive_state.is_none_or(|wanted| wanted == state)
                    && (!args.left || state.is_left())
            })
            .collect();
        let (paged, meta) =
            crate::paging::paginate("directives list", filtered, |n: &String| n.clone(), &page)?;
        // Refresh item notes for settled directives on this page
        let loaded = read(&repo, paged.iter().map(String::as_str))?;
        (loaded, paged, Vec::new(), meta)
    } else {
        let mut seen = HashSet::new();
        let asked: Vec<String> = args
            .directives
            .iter()
            .filter(|number| seen.insert(number.as_str()))
            .cloned()
            .collect();
        let read = read(&repo, asked.iter().map(String::as_str))?;
        let (known_asked, not_found): (Vec<String>, Vec<String>) = if read.known.has_registered() {
            asked
                .into_iter()
                .partition(|number| read.known.is_named(number))
        } else {
            (asked, Vec::new())
        };
        let filtered: Vec<String> =
            if args.left || args.directive_state.is_some() || wanted_kind.is_some() {
                known_asked
                    .into_iter()
                    .filter(|number| {
                        let actual = read
                            .known
                            .registered_info(number)
                            .map_or(DirectiveKind::Actionable, |(_, _, k)| k);
                        if let Some(kind) = wanted_kind {
                            if actual != kind {
                                return false;
                            }
                        } else if args.left && actual == DirectiveKind::Standing {
                            return false;
                        }
                        let state = read.known.judge(number).state;
                        args.directive_state.is_none_or(|wanted| wanted == state)
                            && (!args.left || state.is_left())
                    })
                    .collect()
            } else {
                known_asked
            };
        let (paged, meta) =
            crate::paging::paginate("directives list", filtered, |n: &String| n.clone(), &page)?;
        (read, paged, not_found, meta)
    };
    let refs: Vec<&str> = owned_numbers.iter().map(String::as_str).collect();
    let (directives, not_read) = lines(&read, &refs, false);
    let report = DirectiveListReport {
        directives,
        not_found,
        not_read,
        private_not_counted: Some(read.private_not_counted).filter(|count| *count > 0),
        only_repository: read.alone.then_some(read.here),
    };
    Ok((report, meta))
}

fn get(args: &DirectiveGetArgs) -> Result<DirectiveReport, CliError> {
    let repo = resolve_repo_root(&args.repo);
    let part = args.id.replace('~', "/");
    let read = read(&repo, [args.id.as_str(), &part])?;
    // a number can hold a `~` itself
    let number = if read.known.is_named(&args.id) {
        &args.id
    } else {
        &part
    };
    if read.known.has_registered() && !read.known.is_named(number) {
        return Err(refused(
            "DIRECTIVE_NOT_FOUND",
            format!("directive `{number}` is not registered"),
        )
        .field("/id")
        .hint(atip::Hint::text(
            "register the directive with `canon directives register` or run `canon directives list` with no ids",
        )));
    }
    let (mut lines, not_read) = lines(&read, &[number], true);
    Ok(DirectiveReport {
        directive: lines.remove(0),
        not_read,
        private_not_counted: Some(read.private_not_counted).filter(|count| *count > 0),
        only_repository: read.alone.then_some(read.here),
    })
}

fn work_text(work: &DirectiveWork) -> String {
    let mut text = work.id.clone();
    if let Some(repository) = &work.repository {
        text = format!("{text} in {repository}");
    }
    if let Some(title) = &work.title {
        text = format!("{text}  {title}");
    }
    text = format!("{text}  {}", work.state.as_str());
    if let Some(number) = &work.directive {
        text = format!("{text}, names {number}");
    }
    text
}

fn say(line: &DirectiveLine) {
    let day = |at: &DateTime<Utc>| at.format("%Y-%m-%d").to_string();
    let moved = line.moved_at.as_ref().map_or_else(
        || "nothing happened yet".to_string(),
        |at| format!("last moved {}", day(at)),
    );
    println!("{}  {}  {moved}", line.directive, line.state.as_str());
    if let Some(said) = &line.line {
        let why = said.decision.as_ref().or(said.reason.as_ref());
        println!(
            "  {} by {} on {}{}{}",
            said.event,
            said.actor,
            day(&said.at),
            said.repository
                .as_ref()
                .map_or_else(String::new, |repository| format!(" in {repository}")),
            why.map_or_else(String::new, |why| format!(": {why}"))
        );
    }
    for work in &line.works {
        println!("  work {}", work_text(work));
    }
    for item in &line.into {
        let place = item
            .repository
            .as_ref()
            .map_or_else(String::new, |repository| format!("{repository}:"));
        println!(
            "  into {place}{}{}{}",
            item.item,
            if item.built_since {
                "  built since"
            } else {
                "  not built since"
            },
            if item.instead.is_empty() {
                String::new()
            } else {
                format!("  dropped for {}", item.instead.join(", "))
            }
        );
        for counted in item.counted.iter().flatten() {
            let works = if counted.works.is_empty() {
                String::new()
            } else {
                format!("  work {}", counted.works.join(", "))
            };
            println!("    {}  {}{works}", counted.id, counted.state.as_str());
        }
    }
    for part in &line.parts {
        println!("  {}  {}", part.directive, part.state.as_str());
    }
    for work in &line.beside {
        println!("  beside: work {}", work_text(work));
    }
    if let Some(count) = line.not_read_count {
        println!("  not sure: {count} not read, named below");
    }
    if let Some(closed) = line.closed_repositories {
        println!("  {closed} repositories you may not read name it");
    }
}

/// What is said once, below all lines.
fn say_once(not_found: &[String], not_read: &[Unread], private: Option<usize>, only: Option<&str>) {
    if !not_found.is_empty() {
        println!("not found: {}", not_found.join(", "));
    }
    for unread in not_read {
        println!("not read: {}: {}", unread.name, unread.reason);
    }
    if let Some(count) = private {
        println!("{count} private work(s) you may not read are not counted");
    }
    if let Some(repository) = only {
        println!("only {repository} was read: no canon server says what other repositories know");
    }
}

pub(crate) fn run_list(args: &DirectiveListArgs) -> u8 {
    match list(args) {
        Ok((report, meta)) => {
            if args.json {
                crate::json_out::data_with_meta("directives list", &report, meta.to_json());
                return 0;
            }
            for line in &report.directives {
                say(line);
            }
            if report.directives.is_empty() {
                println!("none of them");
            }
            if let Some(line) = meta.human_line() {
                println!("{line}");
            }
            say_once(
                &report.not_found,
                &report.not_read,
                report.private_not_counted,
                report.only_repository.as_deref(),
            );
            0
        }
        Err(e) => e.emit("canon directives list", args.json),
    }
}

pub(crate) fn run_get(args: &DirectiveGetArgs) -> u8 {
    match get(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("directives get", &report);
                return 0;
            }
            say(&report.directive);
            say_once(
                &[],
                &report.not_read,
                report.private_not_counted,
                report.only_repository.as_deref(),
            );
            0
        }
        Err(e) => e.emit("canon directives get", args.json),
    }
}
