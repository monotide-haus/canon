//! `canon directives migrate-links`: bulk-import directive-to-work links from an external ledger JSON file.
//!
//! Records append-only `DirectiveContent::LinkWork` events without mutating closed works, skips duplicates
//! and missing work ids cleanly, and reports per-item outcomes and aggregate counts.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::{DirectiveContent, DirectiveEventId, paths};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::read;
use crate::cli::directives::DirectiveMigrateLinksArgs;
use crate::cli_error::{CliError, CliErrorExt as _, refused};
use crate::items::say::Call;
use crate::json_out::Report;
use crate::works::db::DbError;
use crate::works::place::Place;
use crate::works::record;

/// One entry in the JSON input passed to `canon directives migrate-links --from <FILE>`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LinkEntry {
    directive: String,
    work: String,
    #[serde(default)]
    repository: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

/// Top-level JSON input: either a bare array or `{ "links": [...] }`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum LinkInput {
    Array(Vec<LinkEntry>),
    Wrapped { links: Vec<LinkEntry> },
}

/// Outcome of one entry in `canon directives migrate-links`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MigratedLinkItem {
    pub directive: String,
    pub work: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// `migrated`, `would_migrate`, `skipped_already_linked`, `skipped_missing_work`, or `skipped_invalid`.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Summary report emitted by `canon directives migrate-links`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveMigrateLinksReport {
    pub total: usize,
    pub migrated: usize,
    pub skipped_already_linked: usize,
    pub skipped_missing_work: usize,
    pub skipped_invalid: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    pub items: Vec<MigratedLinkItem>,
}

impl Report for DirectiveMigrateLinksReport {}

fn load_entries(path: &Path) -> Result<Vec<LinkEntry>, CliError> {
    let text = canon_store::eio::read_to_string(path).map_err(|e| {
        refused(
            "WORK_FILE_INVALID",
            format!("cannot read `{}`: {e}", path.display()),
        )
        .field("/from")
        .hint(atip::Hint::text(
            "pass a readable JSON file containing `[{\"directive\": \"...\", \"work\": \"...\"}]` or `{\"links\": [...]}`",
        ))
    })?;
    let parsed: LinkInput = serde_json::from_str(&text).map_err(|e| {
        refused(
            "WORK_FILE_INVALID",
            format!("`{}` is not valid link migration JSON: {e}", path.display()),
        )
        .field("/from")
        .hint(atip::Hint::text(
            "expected a JSON array of `{directive, work, repository?, reason?}` objects or `{\"links\": [...]}`",
        ))
    })?;
    Ok(match parsed {
        LinkInput::Array(v) | LinkInput::Wrapped { links: v } => v,
    })
}

/// Maps `work.id` -> set of repository names where that work exists in the index.
fn existing_works(place: &Place) -> Result<HashMap<String, Vec<String>>, DbError> {
    let mut stmt = place.db.conn().prepare_cached(
        "SELECT work.id, repository.name FROM work JOIN repository ON repository.id = work.repository",
    )?;
    let mut rows = stmt.query([])?;
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let repo: String = row.get(1)?;
        map.entry(id).or_default().push(repo);
    }
    Ok(map)
}

/// Existing `(directive_number, work_id, repository)` pairs already linked in the SQLite `directive` table.
fn existing_direct_links(place: &Place) -> Result<HashSet<(String, String, String)>, DbError> {
    let mut stmt = place.db.conn().prepare_cached(
        "SELECT directive.number, work.id, repository.name \
         FROM directive \
         JOIN work ON work.key = directive.work \
         JOIN repository ON repository.id = work.repository",
    )?;
    let mut rows = stmt.query([])?;
    let mut set = HashSet::new();
    while let Some(row) = rows.next()? {
        let number: String = row.get(0)?;
        let work_id: String = row.get(1)?;
        let repo: String = row.get(2)?;
        set.insert((super::bare(&number).to_string(), work_id, repo));
    }
    Ok(set)
}

fn migrate(args: &DirectiveMigrateLinksArgs) -> Result<DirectiveMigrateLinksReport, CliError> {
    let entries = load_entries(&args.from)?;
    let asked = serde_json::json!({
        "call": "directives migrate-links",
        "from": args.from.display().to_string(),
        "count": entries.len(),
    });
    let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
    call.dry_run = args.dry.dry_run;

    let works_map = existing_works(&call.place).map_err(|e| crate::works::place::db_error(&e))?;
    let direct_links =
        existing_direct_links(&call.place).map_err(|e| crate::works::place::db_error(&e))?;
    let existing_lines = read::lines(&call.place, &mut std::collections::BTreeMap::new())?;

    // Track already-linked `(directive, work_id, Option<repo>)` from LinkWork lines and this batch.
    let mut line_links: HashSet<(String, String, Option<String>)> = HashSet::new();
    for line in &existing_lines {
        if let DirectiveContent::LinkWork {
            work, repository, ..
        } = &line.event.content
        {
            line_links.insert((
                super::bare(&line.event.directive).to_string(),
                work.clone(),
                repository.clone(),
            ));
        }
    }

    if !entries.is_empty() {
        record::check_line_of(
            &call.place,
            RecordKind::DirectiveEvent,
            "the lines about directives",
            paths::DIRECTIVE_EVENTS_KEPT,
        )?;
    }

    let mut report = DirectiveMigrateLinksReport {
        total: entries.len(),
        migrated: 0,
        skipped_already_linked: 0,
        skipped_missing_work: 0,
        skipped_invalid: 0,
        dry_run: call.dry_run,
        items: Vec::with_capacity(entries.len()),
    };

    for entry in entries {
        let directive = entry.directive.trim().to_string();
        let work = entry.work.trim().to_string();
        let repository = entry
            .repository
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let reason = entry
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        if let Err(err) = super::check_number("/directive", &directive) {
            report.skipped_invalid += 1;
            report.items.push(MigratedLinkItem {
                directive,
                work,
                repository,
                status: "skipped_invalid".to_string(),
                id: None,
                detail: Some(err.message().to_string()),
            });
            continue;
        }
        if work.is_empty() || work.chars().any(|c| c.is_whitespace() || c.is_control()) {
            report.skipped_invalid += 1;
            report.items.push(MigratedLinkItem {
                directive,
                work,
                repository,
                status: "skipped_invalid".to_string(),
                id: None,
                detail: Some("work id is empty or contains whitespace".to_string()),
            });
            continue;
        }

        let Some(repos) = works_map.get(&work) else {
            report.skipped_missing_work += 1;
            report.items.push(MigratedLinkItem {
                directive,
                work,
                repository,
                status: "skipped_missing_work".to_string(),
                id: None,
                detail: Some("work id not found in works index".to_string()),
            });
            continue;
        };
        if let Some(ref want_repo) = repository
            && !repos.iter().any(|r| r == want_repo)
        {
            let detail = format!("work id not found in repository `{want_repo}`");
            report.skipped_missing_work += 1;
            report.items.push(MigratedLinkItem {
                directive,
                work,
                repository,
                status: "skipped_missing_work".to_string(),
                id: None,
                detail: Some(detail),
            });
            continue;
        }

        let already_direct = match &repository {
            Some(r) => direct_links.contains(&(directive.clone(), work.clone(), r.clone())),
            None => repos
                .iter()
                .any(|r| direct_links.contains(&(directive.clone(), work.clone(), r.clone()))),
        };
        let already_line =
            line_links.contains(&(directive.clone(), work.clone(), repository.clone()))
                || line_links.contains(&(directive.clone(), work.clone(), None));
        if already_direct || already_line {
            report.skipped_already_linked += 1;
            report.items.push(MigratedLinkItem {
                directive,
                work,
                repository,
                status: "skipped_already_linked".to_string(),
                id: None,
                detail: None,
            });
            continue;
        }

        let event_id = DirectiveEventId::new();
        let event = call.recorder().directive_event(
            event_id,
            directive.clone(),
            call.commit(),
            DirectiveContent::LinkWork {
                work: work.clone(),
                repository: repository.clone(),
                reason,
            },
        );
        if !call.dry_run {
            record::persist_line(&call.place, &event)?;
        }
        line_links.insert((directive.clone(), work.clone(), repository.clone()));
        report.migrated += 1;
        report.items.push(MigratedLinkItem {
            directive,
            work,
            repository,
            status: if call.dry_run {
                "would_migrate".to_string()
            } else {
                "migrated".to_string()
            },
            id: (!call.dry_run).then(|| event_id.to_string()),
            detail: None,
        });
    }

    if !call.dry_run {
        call.place.answered()?;
    }

    Ok(report)
}

pub(crate) fn run(args: &DirectiveMigrateLinksArgs) -> u8 {
    match migrate(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("directives migrate-links", &report);
                return 0;
            }
            let dry = if report.dry_run { " (dry run)" } else { "" };
            println!(
                "migrate-links{dry}: total={} migrated={} skipped_already_linked={} skipped_missing_work={} skipped_invalid={}",
                report.total,
                report.migrated,
                report.skipped_already_linked,
                report.skipped_missing_work,
                report.skipped_invalid,
            );
            0
        }
        Err(e) => e.emit("canon directives migrate-links", args.json),
    }
}
