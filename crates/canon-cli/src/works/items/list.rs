//! `canon items list`: the items with what their lines and rows say.

use std::path::Path;

use super::item_state::design::{DesignProgress, Progress};
use super::item_state::{self, Ground, RowEvidence, States};
use super::load::configured;
use super::{ItemListReport, Items, ListedItem, SCENARIOS};
use crate::cli::items::ItemListArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::paging::PageMeta;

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

pub(crate) fn list(args: &ItemListArgs) -> Result<(ItemListReport, PageMeta), CliError> {
    let page = args.page.page();
    crate::paging::resume("items list", &page)?;
    let repo = resolve_repo_root(&args.repo);
    let items = Items::read(&repo)?;
    let mut states = States::read(&repo, &items, &[])?;
    let Items { items, sources, .. } =
        items.select(args.source.as_deref(), args.below.as_deref())?;
    states.ask(items.iter().map(|item| item.id.as_str()));
    let mut designs = states.designs(&repo, &items);
    states.not_compared.append(&mut designs.not_compared);
    let items = items
        .into_iter()
        .map(|item| {
            let judged = states.judged(&item.id);
            let design = designs.sections.remove(&item.id);
            ListedItem::new(item, judged, design)
        })
        .filter(|listed| args.item_state.is_none_or(|wanted| wanted == listed.state))
        .filter(|listed| {
            let design = listed.design.as_ref();
            !args.out_of_step || design.is_some_and(DesignProgress::is_out_of_step)
        })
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

/// How far a section of the design is built, for people.
fn said_of_design(design: &DesignProgress) -> String {
    let said = match design.progress {
        Progress::Built if !design.text_ahead.is_empty() => "built, and its text changed since",
        Progress::Built if !design.code_changed.is_empty() => {
            "built, and its code changed since while its text did not"
        }
        Progress::Built => "built",
        Progress::PartlyBuilt => "partly built",
        Progress::InWork => "being built",
        Progress::TextFirst => "written, not built yet",
        Progress::Unchecked => "no record says whether it is built",
    };
    let mut by: Vec<String> = design
        .text_ahead
        .iter()
        .filter_map(|ground| match ground {
            Ground::Work { id, .. } => Some(format!("work {id}")),
            Ground::Line { event, .. } => Some(format!("marked `{event}`")),
            Ground::Retired { .. } | Ground::Scenario { .. } | Ground::Row { .. } => None,
        })
        .collect();
    by.extend(design.text_first_below.iter().cloned());
    by.extend(design.code_changed.iter().cloned());
    if by.is_empty() {
        said.to_string()
    } else {
        format!("{said}: {}", by.join(", "))
    }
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
                if let Some(design) = &listed.design {
                    println!("  {}", said_of_design(design));
                }
                for said in listed.row_evidence.iter().flat_map(said_of_row) {
                    println!("  {said}");
                }
            }
            if let Some(line) = meta.human_line() {
                println!("{line}");
            }
            for source in &report.sources {
                if let Some(without @ 1..) = source.headings_without_id {
                    println!(
                        "{without} heading(s) of `{}` have no id and are no items: `## Title {{#name}}` makes one",
                        source.id
                    );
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
