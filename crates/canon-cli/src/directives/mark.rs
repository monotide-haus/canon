//! `canon directives mark`: one line about a directive.
//!
//! It is written as a line about an item is ([`crate::items::say`]): the id comes from the key, so a repeat finds the line an
//! earlier call left among the lines themselves.

use std::collections::BTreeMap;

use canon_model::envelope::RecordKind;
use canon_model::{DirectiveContent, DirectiveEvent, DirectiveEventId, paths};
use rusqlite::OptionalExtension as _;
use schemars::JsonSchema;
use serde::Serialize;

use super::rule::{Known, Line, SettledInto};
use super::{note, read};
use crate::cli::directives::{DirectiveMarkArg, DirectiveMarkArgs};
use crate::cli_error::{CliError, failed, refused};
use crate::items::ItemState;
use crate::items::say::{Call, EMPTY_PLACES, not_found};
use crate::json_out::Report;
use crate::works::act;
use crate::works::compare::ItemRef;
use crate::works::db::DbError;
use crate::works::place::Place;
use crate::works::record;

/// What a `directives mark` recorded.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveMarkReport {
    /// The id of the line's record; absent with `--dry-run`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Whether nothing was written because of `--dry-run`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    pub directive: String,
    /// What it says: `settled`, `answered`, `nothing` or `open`.
    pub event: String,
    /// The items it is settled into.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub into: Vec<String>,
    /// Those of them that were built before this line. They do not make the directive `done`: only what is built after it does.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub built_before: Vec<String>,
    /// The call to make instead when what was built before is enough.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub if_enough: Option<String>,
}

impl Report for DirectiveMarkReport {}

/// Refuses a `--reason` that is only the empty place of a printed form.
pub(crate) fn check_reason(given: Option<&str>) -> Result<(), CliError> {
    let Some(given) = given else {
        return Ok(());
    };
    let is_form = given.starts_with('<') && given.ends_with('>');
    let is_empty_place = EMPTY_PLACES
        .iter()
        .chain(&["reason", "text"])
        .any(|empty| given.eq_ignore_ascii_case(empty));
    if !is_form && !is_empty_place {
        return Ok(());
    }
    Err(refused(
        "INPUT_INVALID",
        "`--reason` says no reason: it is the empty place of the form",
    )
    .reason("VALIDATOR")
    .field("/reason")
    .hint(atip::Hint::text(
        "say in one line of your own why there is nothing to do, or why it is open again",
    )))
}

/// The items `given` as this repository names them, each once.
fn into_here(call: &Call<'_>, directive: &str, given: &[String]) -> Result<Vec<String>, CliError> {
    let here = &call.place.here;
    let mut into: Vec<String> = Vec::with_capacity(given.len());
    for (at, given) in given.iter().enumerate() {
        let field = format!("/into/{at}");
        let item = ItemRef::parse(given, here);
        if !item.is_item() {
            return Err(not_found(
                &field,
                format!("`{given}` is an address and no item"),
                "`canon items list` shows the items there are",
            ));
        }
        if item.repository != *here {
            let there = &item.repository;
            return Err(refused(
                "DIRECTIVE_CONFLICT",
                format!("`{given}` is an item of `{there}`, and a line settles a directive into items of the repository it is written in, `{here}`"),
            )
            .reason("NOT_SETTLED_HERE")
            .field(field)
            .hint(atip::Hint::text(format!(
                "in `{there}` run `canon directives mark {directive} settled --into {}`; what is settled in several repositories counts together",
                item.item
            ))));
        }
        call.require_here(&field, &item.item)?;
        call.require_new(&field, &item.item)?;
        if !into.contains(&item.item) {
            into.push(item.item);
        }
    }
    Ok(into)
}

/// The line of this repository with the id `id`.
fn held(place: &Place, id: DirectiveEventId) -> Result<Option<DirectiveEvent>, CliError> {
    let body: Option<String> = place
        .db
        .conn()
        .prepare_cached("SELECT body FROM directive_line JOIN repository ON repository.id = directive_line.repository WHERE repository.name = ?1 AND directive_line.id = ?2")
        .and_then(|mut body| {
            body.query_row([&place.here, &id.to_string()], |row| row.get(0))
                .optional()
        })
        .map_err(DbError::from)?;
    body.map(|body| serde_json::from_str(&body))
        .transpose()
        .map_err(|error| failed("INTERNAL", error.to_string()))
}

/// Records the line, unless an earlier call with the same key did. Gives the line, and whether it is new.
fn record(
    call: &mut Call<'_>,
    args: &DirectiveMarkArgs,
) -> Result<(DirectiveEvent, bool), CliError> {
    let id = call.ids().directive_event()?;
    if call.is_repeatable() && !call.dry_run {
        if let Some(earlier) = held(&call.place, id)? {
            call.place.answered()?;
            return Ok((earlier, false));
        }
        if call.place.repeat {
            return Err(failed(
                "INTERNAL",
                "an earlier call with this key was recorded, and its line is not there",
            ));
        }
    }
    let reason = || args.reason.clone().unwrap_or_default();
    let content = match args.mark {
        DirectiveMarkArg::Settled => DirectiveContent::Settled {
            into: into_here(call, &args.directive, &args.into)?,
        },
        DirectiveMarkArg::Answered => DirectiveContent::Answered {
            decision: args.decision.clone().unwrap_or_default(),
        },
        DirectiveMarkArg::Done => {
            let evidence = args.evidence.clone().ok_or_else(|| {
                refused(
                    "INPUT_INVALID",
                    "`directives mark done` requires `--evidence <TEXT>`",
                )
                .reason("VALIDATOR")
                .field("/evidence")
            })?;
            DirectiveContent::Done {
                evidence,
                work: args.work.clone(),
            }
        }
        DirectiveMarkArg::Standing => {
            let enforced_by = args.enforced_by.clone().ok_or_else(|| {
                refused(
                    "INPUT_INVALID",
                    "`directives mark standing` requires `--enforced-by <REF>`",
                )
                .reason("VALIDATOR")
                .field("/enforced-by")
            })?;
            DirectiveContent::Standing {
                enforced_by,
                reason: args.reason.clone(),
            }
        }
        DirectiveMarkArg::Merged => {
            let commit = args.rev.clone().ok_or_else(|| {
                refused(
                    "INPUT_INVALID",
                    "`directives mark merged` requires `--rev <SHA>`",
                )
                .reason("VALIDATOR")
                .field("/rev")
            })?;
            let pr = args.pr.ok_or_else(|| {
                refused(
                    "INPUT_INVALID",
                    "`directives mark merged` requires `--pr <N>`",
                )
                .reason("VALIDATOR")
                .field("/pr")
            })?;
            DirectiveContent::Merged {
                pr,
                commit,
                repository: args.release_repo.clone(),
            }
        }
        DirectiveMarkArg::Released => {
            let tag = args.tag.clone().ok_or_else(|| {
                refused(
                    "INPUT_INVALID",
                    "`directives mark released` requires `--tag <NAME>`",
                )
                .reason("VALIDATOR")
                .field("/tag")
            })?;
            let commit = args.rev.clone().ok_or_else(|| {
                refused(
                    "INPUT_INVALID",
                    "`directives mark released` requires `--rev <SHA>`",
                )
                .reason("VALIDATOR")
                .field("/rev")
            })?;
            DirectiveContent::Released {
                tag,
                commit,
                repository: args.release_repo.clone(),
            }
        }
        DirectiveMarkArg::Nothing => DirectiveContent::Nothing { reason: reason() },
        DirectiveMarkArg::Open => DirectiveContent::Open { reason: reason() },
        DirectiveMarkArg::ExcludeWork => {
            let work = args.work.clone().ok_or_else(|| {
                refused(
                    "INPUT_INVALID",
                    "`directives mark exclude-work` requires `--work <WORK_ID>`",
                )
                .reason("VALIDATOR")
                .field("/work")
            })?;
            DirectiveContent::ExcludeWork {
                work,
                repository: args.work_repo.clone(),
                reason: reason(),
            }
        }
        DirectiveMarkArg::LinkWork => {
            let work = args.work.clone().ok_or_else(|| {
                refused(
                    "INPUT_INVALID",
                    "`directives mark link-work` requires `--work <WORK_ID>`",
                )
                .reason("VALIDATOR")
                .field("/work")
            })?;
            DirectiveContent::LinkWork {
                work,
                repository: args.work_repo.clone(),
                reason: args.reason.clone(),
            }
        }
    };
    let kind = RecordKind::DirectiveEvent;
    record::check_line_of(
        &call.place,
        kind,
        "the lines about directives",
        paths::DIRECTIVE_EVENTS_KEPT,
    )?;
    let recorder = call.recorder();
    let event = recorder.directive_event(id, args.directive.clone(), call.commit(), content);
    if !call.dry_run {
        record::persist_line(&call.place, &event)?;
        call.place.answered()?;
    }
    Ok((event, true))
}

/// The items of `event` that were wholly built before the line that counts for them.
fn built_before(call: &Call<'_>, event: &DirectiveEvent) -> Result<Vec<String>, CliError> {
    let here = call.place.here.clone();
    let mut lines = read::lines(&call.place, &mut BTreeMap::new())?;
    let is_new = |line: &Line| line.event.event_id != event.event_id;
    if lines.iter().all(is_new) {
        lines.push(Line {
            repository: here.clone(),
            event: event.clone(),
        });
    }
    let mut known = Known::of(Vec::new(), lines);
    let named = known.items_named([event.directive.as_str()]).into_iter();
    let named = named
        .filter(|(repository, _)| *repository == here)
        .map(|(_, item)| item)
        .collect();
    let notes = note::notes(&call.place, &call.items, &call.left_out, named)?;
    if !notes.unsure.is_empty() {
        // no state is sure, so none is said to be built
        return Ok(Vec::new());
    }
    for (item, noted) in notes.items {
        let settled = note::join(&call.place, &here, noted)?;
        known.items.insert((here.clone(), item), settled);
    }
    let is_built_before = |item: &SettledInto<'_>| {
        let is = |state| item.counted.iter().any(|held| held.state == state);
        item.repository == here
            && item.is_read
            && !item.is_built_since
            && is(ItemState::Built)
            && ![ItemState::Open, ItemState::Deferred, ItemState::InWork]
                .into_iter()
                .any(is)
    };
    let judged = known.judge(&event.directive);
    let into = judged.into.iter();
    Ok(into
        .filter(|item| is_built_before(item))
        .map(|item| item.item.to_string())
        .collect())
}

fn mark(args: &DirectiveMarkArgs) -> Result<(DirectiveMarkReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "directives mark", "directive": args.directive, "mark": format!("{:?}", args.mark),
        "into": args.into, "decision": args.decision, "reason": args.reason,
        "pr": args.pr, "rev": args.rev, "tag": args.tag, "release_repo": args.release_repo,
        "evidence": args.evidence, "enforced_by": args.enforced_by,
        "work": args.work, "work_repo": args.work_repo,
    });
    let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
    call.dry_run = args.dry.dry_run;
    let (event, new) = record(&mut call, args)?;
    let into = match &event.content {
        DirectiveContent::Settled { into } => into.clone(),
        _ => Vec::new(),
    };
    let built_before = if into.is_empty() {
        Vec::new()
    } else {
        // the line is there, whatever fails from here on
        built_before(&call, &event).unwrap_or_else(|error| {
            crate::warn_err!(
                "DIRECTIVE_ITEMS_UNCHECKED",
                "whether an item was built before this line could not be told: {error}"
            );
            Vec::new()
        })
    };
    let if_enough = (!built_before.is_empty()).then(|| {
        format!(
            "canon directives mark {} answered --decision <REF>",
            args.directive
        )
    });
    let report = DirectiveMarkReport {
        id: (!call.dry_run).then(|| event.event_id.to_string()),
        dry_run: call.dry_run,
        directive: event.directive.clone(),
        event: event.content.name().to_string(),
        into,
        built_before,
        if_enough,
    };
    Ok((report, new))
}

fn say(report: &DirectiveMarkReport) {
    let what = match report.event.as_str() {
        "settled" => format!("it is settled into {}", report.into.join(", ")),
        "answered" => "it is answered".to_string(),
        "done" => "it is done (verified)".to_string(),
        "standing" => "it is a standing rule".to_string(),
        "merged" => "its change is merged".to_string(),
        "released" => "its change is released".to_string(),
        "nothing" => "there is nothing to do".to_string(),
        "exclude_work" => "excluded work from counting".to_string(),
        "link_work" => "linked work to directive".to_string(),
        _ => "it is open again".to_string(),
    };
    let dry = if report.dry_run {
        " (dry run, nothing written)"
    } else {
        ""
    };
    crate::say!(false, "{}{dry}: {what}", report.directive);
    if let Some(call) = &report.if_enough {
        crate::say!(
            false,
            "  built before this line, so it does not end the directive: {}",
            report.built_before.join(", ")
        );
        crate::say!(false, "  when that is enough: {call}");
    }
}

pub(crate) fn run_mark(args: &DirectiveMarkArgs) -> u8 {
    act::emit("canon directives mark", args.json, mark(args), say)
}
