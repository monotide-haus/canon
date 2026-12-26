//! A call that records events of a work that is there.

use canon_model::work_event::WorkState;
use canon_model::{SessionId, WorkContent, WorkEvent, WorkId};
use serde_json::Value;

use super::find::Found;
use super::hold::Caller;
use super::place::{writer, Place};
use super::record::{self, Ids, Recorder};
use super::report::WorkEventReport;
use super::{found, own};
use crate::cli::works::KeyArgs;
use crate::cli::{AuthorArgs, RepoArgs};
use crate::cli_error::{failed, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::json_out::Report;

/// What one call records: the number of the hold it is written under, and the events in order.
pub(crate) type Said = (Option<u32>, Vec<WorkContent>);

pub(crate) struct Call<'a> {
    pub(crate) place: Place,
    pub(crate) found: Found,
    pub(crate) caller: Caller,
    session: SessionId,
    key: Option<&'a str>,
    asked: Value,
    /// Whether an earlier call with the same key recorded this already.
    repeat: bool,
}

impl<'a> Call<'a> {
    /// The call of `author` on the work that `argument` names as `given`, or on the one work it holds. `asked` is what of the call is the same in a
    /// repeat of it.
    pub(crate) fn begin(
        repo: &RepoArgs,
        author: &AuthorArgs,
        key: &'a KeyArgs,
        (argument, given): (&str, Option<&str>),
        asked: Value,
    ) -> Result<Call<'a>, CliError> {
        let (caller, session) = writer(author)?;
        let place = Place::enter(&resolve_repo_root(repo), Some(&caller))?;
        let key = key.idempotency_key.as_deref();
        let ids = Ids::of(&place, key, &asked);
        let repeat = record::is_repeat(&place, &ids)?;
        let recorded = if repeat {
            record::work_of(&place, &ids)?
        } else {
            None
        };
        let id = match (recorded, given) {
            (Some(id), _) => id,
            (None, Some(given)) => given.to_string(),
            (None, None) => own::only_one(&place, &caller)?,
        };
        let found = found::here(&place, argument, &id)?;
        Ok(Call {
            place,
            found,
            caller,
            session,
            key,
            asked,
            repeat,
        })
    }

    fn ids(&self) -> Ids<'_> {
        Ids::of(&self.place, self.key, &self.asked)
    }

    /// The events an earlier call with the same key recorded.
    fn earlier(&self) -> Result<Vec<WorkEvent>, CliError> {
        let ids = self.ids();
        let mut earlier = Vec::new();
        if !self.repeat {
            return Ok(earlier);
        }
        loop {
            let id = ids.event(earlier.len())?;
            match self
                .found
                .work
                .events
                .iter()
                .find(|event| event.event_id == id)
            {
                Some(event) => earlier.push(event.clone()),
                None => break,
            }
        }
        Ok(earlier)
    }

    /// Records what `say` says, unless an earlier call with the same key did. Gives the events, and whether they are new.
    pub(crate) fn record(
        &mut self,
        say: impl FnOnce(&Self) -> Result<Said, CliError>,
    ) -> Result<(Vec<WorkEvent>, bool), CliError> {
        let earlier = self.earlier()?;
        if !earlier.is_empty() {
            self.place.answered()?;
            return Ok((earlier, false));
        }
        let (hold, contents) = say(self)?;
        let internal =
            |error: canon_model::ids::JoinKeyError| failed("INTERNAL", error.to_string());
        let work = WorkId::parse(&self.found.id).map_err(internal)?;
        let recorder = Recorder::new(&self.place.repo, &self.caller, self.session.clone());
        let ids = self.ids();
        let events = &self.found.work.events;
        let mut seq = events.iter().map(|event| event.seq).max().unwrap_or(0);
        let mut recorded = Vec::with_capacity(contents.len());
        for (at, content) in contents.into_iter().enumerate() {
            seq = seq.saturating_add(1);
            recorded.push(recorder.event(ids.event(at)?, work.clone(), seq, hold, content));
        }
        if !self.repeat {
            record::require_writable(&self.place, &self.found.id, self.found.private)?;
            self.place.settle()?;
            record::note_key(&self.place, &self.ids())?;
            let private = self.found.private.then(|| self.found.state());
            record::write(&self.place, &recorded, private)?;
        }
        Ok((recorded, !self.repeat))
    }

    /// The number of the hold the caller has on the work, for an event anybody may record.
    pub(crate) fn hold_of_caller(&self) -> Result<Option<u32>, CliError> {
        let held = super::hold::read(self.place.db.conn(), &self.place.here, &self.found.id)?;
        Ok(held
            .filter(|held| held.is_of(&self.caller))
            .map(|held| held.number))
    }

    /// [`Self::record`] for a call that answers with the first of its events alone.
    pub(crate) fn answer(
        &mut self,
        say: impl FnOnce(&Self) -> Result<Said, CliError>,
    ) -> Result<(WorkEventReport, bool), CliError> {
        let (events, new) = self.record(say)?;
        Ok((self.report(&events)?, new))
    }

    /// The report of a call that answers with the first of `events`.
    pub(crate) fn report(&self, events: &[WorkEvent]) -> Result<WorkEventReport, CliError> {
        let event = events
            .first()
            .ok_or_else(|| failed("INTERNAL", "the call recorded no event"))?;
        let given = matches!(event.content, WorkContent::HandOver(_));
        let report = WorkEventReport {
            id: self.found.id.clone(),
            event: event.event_id.to_string(),
            state: match event.content {
                WorkContent::Withdraw { .. } => WorkState::Withdrawn,
                _ => self.found.state(),
            },
            // the hand-over takes the number after the hold it ends, and the next holder the one after that
            hold: event
                .hold
                .filter(|_| given)
                .map(|hold| hold.saturating_add(2)),
        };
        Ok(report)
    }
}

/// Answers the call of `canon <command>`; `text` says it to a person.
pub(crate) fn emit<R: Report>(
    command: &'static str,
    json: bool,
    done: Result<(R, bool), CliError>,
    text: impl FnOnce(&R),
) -> u8 {
    match done {
        Ok((report, new)) => {
            if !new {
                crate::json_out::mark_unchanged();
            }
            if json {
                crate::json_out::data(command.trim_start_matches("canon "), &report);
            } else {
                text(&report);
            }
            0
        }
        Err(error) => error.emit(command, json),
    }
}
