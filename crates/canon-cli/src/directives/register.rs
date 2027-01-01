//! `canon directives register`: append-only, idempotent registration of an external directive id.
//!
//! Stores only the directive id, timestamp, provenance `source_ref`, and `directive_kind` (`actionable` | `standing`).
//! Directive text is never stored in canon.

use canon_model::envelope::RecordKind;
use canon_model::{DirectiveContent, DirectiveEvent, DirectiveEventId, DirectiveKind, paths};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli::directives::DirectiveRegisterArgs;
use crate::cli_error::{CliError, CliErrorExt as _, failed, refused};
use crate::items::say::Call;
use crate::json_out::Report;
use crate::works::db::DbError;
use crate::works::place::Place;
use crate::works::record;

/// What `canon directives register` recorded or found already registered.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectiveRegisterReport {
    /// The id of the registration record; absent with `--dry-run` for a new registration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub directive: String,
    pub source_ref: String,
    pub directive_kind: DirectiveKind,
    pub registered_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub already_registered: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
}

impl Report for DirectiveRegisterReport {}

/// Existing `Registered` event for `directive` in this repository, if any.
fn existing_registration(
    place: &Place,
    directive: &str,
) -> Result<Option<DirectiveEvent>, CliError> {
    let rows = place
        .db
        .conn()
        .prepare_cached(
            "SELECT directive_line.body \
             FROM directive_line \
             JOIN repository ON repository.id = directive_line.repository \
             WHERE repository.name = ?1 AND directive_line.event = 'registered'",
        )
        .and_then(|mut stmt| {
            let mapped = stmt.query_map([&place.here], |row| row.get::<_, String>(0))?;
            mapped.collect::<Result<Vec<_>, _>>()
        })
        .map_err(DbError::from)?;
    let bare = super::bare(directive);
    let mut matches: Vec<DirectiveEvent> = Vec::new();
    for body in rows {
        let ev: DirectiveEvent =
            serde_json::from_str(&body).map_err(|e| failed("INTERNAL", e.to_string()))?;
        if super::bare(&ev.directive) == bare {
            matches.push(ev);
        }
    }
    matches.sort_by_key(DirectiveEvent::place);
    Ok(matches.into_iter().next())
}

pub(crate) fn parse_at(raw: Option<&str>) -> Result<Option<DateTime<Utc>>, CliError> {
    let Some(text) = raw else {
        return Ok(None);
    };
    DateTime::parse_from_rfc3339(text)
        .map(|dt| Some(dt.with_timezone(&Utc)))
        .or_else(|e| {
            chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
                .ok()
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|dt| Some(dt.and_utc()))
                .ok_or(e)
        })
        .map_err(|e| {
            refused(
                "INPUT_INVALID",
                format!("invalid `--at` timestamp `{text}`: {e}"),
            )
            .reason("VALIDATOR")
            .field("/at")
            .hint(atip::Hint::text(
                "pass an RFC 3339 timestamp such as `2027-01-01T00:00:00Z`",
            ))
        })
}

fn register(args: &DirectiveRegisterArgs) -> Result<DirectiveRegisterReport, CliError> {
    let directive = super::number_from_id(&args.id);
    super::check_number("/id", &directive)?;
    let requested_at = parse_at(args.at.as_deref())?;
    let kind: DirectiveKind = args.directive_kind.into();
    let asked = serde_json::json!({
        "call": "directives register",
        "id": directive,
        "source_ref": args.source_ref,
        "directive_kind": kind.as_str(),
        "at": args.at,
    });
    let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
    call.dry_run = args.dry.dry_run;

    if let Some(earlier) = existing_registration(&call.place, &directive)? {
        let (source_ref, directive_kind) = match earlier.content {
            DirectiveContent::Registered {
                source_ref,
                directive_kind,
            } => (source_ref, directive_kind),
            _ => (args.source_ref.clone(), kind),
        };
        if !call.dry_run {
            call.place.answered()?;
            crate::json_out::mark_unchanged();
        }
        return Ok(DirectiveRegisterReport {
            id: Some(earlier.event_id.to_string()),
            directive,
            source_ref,
            directive_kind,
            registered_at: earlier.envelope.at,
            already_registered: true,
            dry_run: call.dry_run,
        });
    }

    let id: DirectiveEventId = call.ids().directive_event()?;
    record::check_line_of(
        &call.place,
        RecordKind::DirectiveEvent,
        "the lines about directives",
        paths::DIRECTIVE_EVENTS_KEPT,
    )?;
    let recorder = call.recorder();
    let mut event = recorder.directive_event(
        id,
        directive.clone(),
        call.commit(),
        DirectiveContent::Registered {
            source_ref: args.source_ref.clone(),
            directive_kind: kind,
        },
    );
    if let Some(at) = requested_at {
        event.envelope.at = at;
    }
    if !call.dry_run {
        record::persist_line(&call.place, &event)?;
        call.place.answered()?;
    }

    Ok(DirectiveRegisterReport {
        id: (!call.dry_run).then(|| event.event_id.to_string()),
        directive,
        source_ref: args.source_ref.clone(),
        directive_kind: kind,
        registered_at: event.envelope.at,
        already_registered: false,
        dry_run: call.dry_run,
    })
}

pub(crate) fn run(args: &DirectiveRegisterArgs) -> u8 {
    match register(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("directives register", &report);
                return 0;
            }
            if report.dry_run {
                println!(
                    "dry run: would register directive {} ({}, source {})",
                    report.directive,
                    report.directive_kind.as_str(),
                    report.source_ref
                );
            } else if report.already_registered {
                println!(
                    "directive {} already registered ({}, source {})",
                    report.directive,
                    report.directive_kind.as_str(),
                    report.source_ref
                );
            } else {
                println!(
                    "registered directive {} ({}, source {})",
                    report.directive,
                    report.directive_kind.as_str(),
                    report.source_ref
                );
            }
            0
        }
        Err(e) => e.emit("canon directives register", args.json),
    }
}
