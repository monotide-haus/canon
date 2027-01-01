//! What an answer says of a work.

use std::collections::{HashMap, HashSet};

use canon_model::WorkContent;
use canon_model::work_event::{
    HandOver, ImportedDraft, RowOutcome, RowState, WorkImport, WorkResult, WorkRow, WorkState,
};
use canon_model::works_place::shown_time;
use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};
use sha2::{Digest as _, Sha256};

use super::compare::{ItemRef, Overlap, Shared};
use super::db::DbError;
use super::find::{self, Found};
use super::hold;
use super::place::Place;
use super::report::{Brief, Draft, Given, Overlapping, RowCount, Settled, Wait, WorkLine};

/// A time as an answer shows it: UTC, in whole seconds.
pub(crate) fn time(at: DateTime<Utc>) -> String {
    shown_time(at)
}

/// `item` as it is written in the repository `here`.
pub(crate) fn item(item: &ItemRef, here: &str) -> String {
    if item.repository == here || !item.is_item() {
        item.item.clone()
    } else {
        format!("{}:{}", item.repository, item.item)
    }
}

/// What a work of the repository `of` is about, as its record says it, an issue or a pull request in its one spelling.
pub(crate) fn about(targets: &[String], of: &str) -> Vec<String> {
    let one = |target: &String| match ItemRef::issue(target) {
        Some(issue) => item(&issue, of),
        None => target.clone(),
    };
    targets.iter().map(one).collect()
}

/// The results of a work, as `<row>: <place>`, each with what opens it. Those another tool knew have no row.
pub(crate) fn results(found: &Found) -> Vec<String> {
    let known = found.work.import().and_then(|import| import.ended.as_ref());
    let known = known.map_or(&[][..], |ended| ended.results.as_slice());
    known
        .iter()
        .cloned()
        .chain(
            found
                .work
                .closings()
                .flat_map(|(_, closing)| &closing.results)
                .map(result),
        )
        .collect()
}

pub(crate) fn result(result: &WorkResult) -> String {
    let (place, value) = result.is.name_and_value();
    let place = match place {
        "passed_to" => "passed to",
        place => place,
    };
    format!("{}: {place} {value}", result.row.as_str())
}

/// Whether the work is the last one named as the current result of one of its items, of those the caller may read: another one
/// that takes its place would else be seen by what is missing.
pub(crate) fn is_current(place: &Place, key: i64) -> Result<bool, DbError> {
    let mut named = place.db.conn().prepare_cached(
        "SELECT mine.repository, mine.item, work.key, repository.name, work.private FROM target AS mine
           JOIN target AS theirs ON theirs.repository = mine.repository AND theirs.item = mine.item
           JOIN work ON work.key = theirs.work JOIN repository ON repository.id = work.repository
         WHERE mine.work = ?1 AND EXISTS (SELECT 1 FROM result WHERE result.work = work.key AND result.current)
         ORDER BY mine.repository, mine.item, work.ended_at DESC, work.key DESC",
    )?;
    let named = named.query_map([key], |row| {
        Ok((
            (row.get::<_, String>(0)?, row.get::<_, String>(1)?),
            row.get::<_, i64>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, bool>(4)?,
        ))
    })?;
    let mut last = None;
    for row in named {
        let (item, work, repository, private) = row?;
        if last.as_ref() == Some(&item) || !place.shows(&repository, private) {
            continue;
        }
        if work == key {
            return Ok(true);
        }
        last = Some(item);
    }
    Ok(false)
}

pub(crate) fn line(place: &Place, found: &Found) -> Result<WorkLine, DbError> {
    let opening = found.work.opening().map(|(_, opening)| opening);
    let state = found.state();
    let holder = if state == WorkState::Open && !found.hidden {
        hold::read(place.db.conn(), &found.repository, &found.id)?
            .and_then(|held| held.holder(Utc::now(), place.silent_after))
    } else {
        None
    };
    let reason = found.work.end().and_then(|end| end.reason);
    Ok(WorkLine {
        id: found.id.clone(),
        repository: (found.repository != place.here).then(|| found.repository.clone()),
        state,
        kind: opening.map(|opening| opening.work_kind),
        title: found.work.title().map(str::to_string),
        for_repositories: found.work.for_repositories().map(<[String]>::to_vec),
        undescribed: state == WorkState::Open && found.work.is_undescribed(),
        about: opening.map_or_default(|opening| about(&opening.targets, &found.repository)),
        holder,
        reason: reason.map(str::to_string),
        results: results(found),
        current: state == WorkState::Closed && !found.hidden && is_current(place, found.key)?,
        private: found.private,
    })
}

/// The ids the work had in the tool it came from.
pub(crate) fn former_ids(found: &Found) -> Vec<String> {
    let import = found.work.import();
    import.map_or_default(|import| import.former_ids.clone())
}

/// When the work was opened. Of a private one the caller may not read, only the time of its first event is known.
pub(crate) fn opened_at(found: &Found) -> Option<String> {
    let work = &found.work;
    let at = work
        .opened_at()
        .or_else(|| Some(work.events.first()?.envelope.at));
    at.map(time)
}

/// Who the work is meant for, and what came of its last hold.
pub(crate) fn given(place: &Place, found: &Found) -> Result<Given, DbError> {
    if found.hidden {
        return Ok(Given::default());
    }
    let held = hold::read(place.db.conn(), &found.repository, &found.id)?;
    let shifts = match (&held, found.work.import()) {
        (Some(held), _) => held.shifts,
        (None, Some(import)) => import.shifts,
        (None, None) => 0,
    };
    Ok(Given {
        receiver: found.work.receiver().map(str::to_string),
        released: held
            .and_then(|held| held.ended)
            .filter(|_| found.state() == WorkState::Open)
            .map(|ended| ended.released()),
        shifts: Some(shifts),
    })
}

/// How the last hold ended, when nobody holds the work.
pub(crate) fn hold_ended(place: &Place, found: &Found) -> Result<Option<String>, DbError> {
    if found.state() != WorkState::Open || found.hidden {
        return Ok(None);
    }
    let held = hold::read(place.db.conn(), &found.repository, &found.id)?;
    Ok(held.and_then(|held| Some(format!("hold {} {}", held.number, held.ended?.text()))))
}

/// The questions, waits and blocks of a work: those that stand first.
pub(crate) fn waits(found: &Found) -> Vec<Wait> {
    let mut settled = HashMap::new();
    for event in &found.work.events {
        if let WorkContent::Settle(settlement) = &event.content {
            settled.entry(settlement.of).or_insert((event, settlement));
        }
    }
    let mut waits: Vec<Wait> = found
        .work
        .stops()
        .map(|stop| Wait {
            event: stop.id.to_string(),
            kind: stop.kind.to_string(),
            wait_kind: stop.wait_kind,
            on: stop.on.to_string(),
            reference: stop.reference.map(str::to_string),
            note: stop.note.map(str::to_string),
            until: stop.until.map(time),
            at: stop.at.map(time),
            settled: settled.get(&stop.id).map(|(end, settlement)| Settled {
                at: time(end.envelope.at),
                by: end.envelope.actor.agent_id.clone(),
                reference: settlement.reference.clone(),
                note: settlement.note.clone(),
            }),
        })
        .collect();
    waits.sort_by_key(|wait| wait.settled.is_some());
    waits
}

/// One thing two works share, in words.
pub(crate) fn shared(shared: &Shared, here: &str) -> String {
    match shared {
        Shared::Item(same) => format!("the item {}", item(same, here)),
        Shared::Rows { rows, of } => format!("{rows} rows of the {of} in the shorter list"),
        Shared::Deliverable(row) => format!("the deliverable {row} for that item"),
        Shared::Above(above) => format!("it is about {}, which lies above", item(above, here)),
        Shared::Below(below) => format!("it is about {}, which lies below", item(below, here)),
    }
}

pub(crate) fn overlapping(place: &Place, overlap: &Overlap) -> Result<Overlapping, DbError> {
    let key: Option<i64> = place
        .db
        .conn()
        .prepare_cached("SELECT work.key FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1 AND work.id = ?2")?
        .query_row(params![overlap.repository, overlap.work], |row| row.get(0))
        .optional()?;
    let Some(key) = key else {
        return Err(DbError::Busy);
    };
    let found = find::load(place, key)?;
    let shared = overlap
        .shared
        .iter()
        .map(|one| shared(one, &place.here))
        .collect();
    Ok(Overlapping {
        work: line(place, &found)?,
        shared,
    })
}

/// A work in one line of text.
pub(crate) fn text(work: &WorkLine) -> String {
    let mut text = work.id.clone();
    if let Some(repository) = &work.repository {
        text = format!("{text} in {repository}");
    }
    match &work.title {
        Some(title) => text.push_str(&format!(
            "  {title}{}",
            if work.private { " (private)" } else { "" }
        )),
        None if work.private => text.push_str("  (private)"),
        None => text.push_str("  (its opening does not read)"),
    }
    text.push_str(&format!("  {}", work.state.as_str()));
    if let Some(holder) = &work.holder {
        text.push_str(&format!(
            ", {} holds it{}",
            holder.actor,
            if holder.silent { " and is silent" } else { "" }
        ));
    } else if work.state == WorkState::Open && work.title.is_some() {
        text.push_str(", nobody holds it");
    }
    if let Some(reason) = &work.reason {
        text.push_str(&format!(": {reason}"));
    }
    match work.for_repositories.as_deref() {
        None => {}
        Some([]) => text.push_str(", for no repository"),
        Some(repositories) => text.push_str(&format!(", for {}", repositories.join(", "))),
    }
    if work.undescribed {
        text.push_str(", nothing says what it is about and delivers");
    }
    if work.current {
        text.push_str(", the current result");
    }
    if !work.results.is_empty() {
        text.push_str(&format!("; {}", work.results.join("; ")));
    }
    text
}

/// The draft a work came with. It is the last one until one is saved here.
fn brought_draft(found: &Found) -> Option<&ImportedDraft> {
    found.work.import()?.draft.as_ref()
}

/// [`brought_draft`] as a single work shows it.
pub(crate) fn brought(found: &Found) -> Option<Draft> {
    brought_draft(found).map(|draft| Draft {
        by: draft.by.clone(),
        number: found.work.import().map_or(0, WorkImport::highest_hold),
        at: time(draft.at),
        text: draft.text.clone(),
    })
}

/// The last draft that was saved here of a work, as a list needs it: without its text.
pub(crate) struct SavedDraft {
    pub(crate) at: String,
    /// Another one for another draft.
    pub(crate) digest: String,
}

/// The last drafts that were saved here of the works of this repository, by the ids of the works.
pub(crate) fn saved_drafts(place: &Place) -> Result<HashMap<String, SavedDraft>, DbError> {
    let mut drafts = place.db.conn().prepare_cached(
        "SELECT work, at, number, actor, body, states FROM draft WHERE repository = ?1
         AND number = (SELECT MAX(last.number) FROM draft AS last WHERE last.repository = draft.repository AND last.work = draft.work)",
    )?;
    let drafts = drafts.query_map([&place.here], |row| {
        let at: String = row.get(1)?;
        let mut hash = Sha256::new_with_prefix(&at);
        hash.update(row.get::<_, i64>(2)?.to_le_bytes());
        for part in 3..=5 {
            let part = row.get_ref(part)?.as_str()?;
            hash.update(part.len().to_le_bytes());
            hash.update(part);
        }
        let digest = canon_model::hex_lower(hash.finalize());
        Ok((row.get(0)?, SavedDraft { at, digest }))
    })?;
    Ok(drafts.collect::<Result<_, _>>()?)
}

/// When the draft [`last_draft`] shows was saved; `saved` is the one of [`saved_drafts`].
pub(crate) fn draft_at(found: &Found, saved: Option<&SavedDraft>) -> Option<String> {
    match saved {
        Some(saved) => Some(saved.at.clone()),
        None => brought_draft(found).map(|draft| time(draft.at)),
    }
}

/// The last draft of a work, and where it said the rows stand. Before one was saved here it is the one the work came with.
pub(crate) fn last_draft(
    place: &Place,
    found: &Found,
) -> Result<Option<(Draft, Vec<RowOutcome>)>, DbError> {
    let held: Option<(Draft, String)> = place
        .db
        .conn()
        .prepare_cached("SELECT actor, number, at, body, states FROM draft WHERE repository = ?1 AND work = ?2 ORDER BY number DESC LIMIT 1")?
        .query_row([&found.repository, &found.id], |row| {
            Ok((
                Draft {
                    by: row.get(0)?,
                    number: row.get(1)?,
                    at: row.get(2)?,
                    text: row.get(3)?,
                },
                row.get(4)?,
            ))
        })
        .optional()?;
    if let Some((draft, states)) = held {
        return Ok(Some((
            draft,
            serde_json::from_str(&states).unwrap_or_default(),
        )));
    }
    Ok(brought(found).map(|draft| (draft, Vec::new())))
}

/// The brief of the last hand-over that has one, and the number of the hold it ended; none for one from another tool, which
/// says nothing of rows.
pub(crate) fn last_brief(found: &Found) -> Option<(Brief, Option<u32>)> {
    found
        .work
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.content {
            WorkContent::HandOver(hand_over) => match &hand_over.how {
                HandOver::Given { brief, rows } => Some((
                    Brief {
                        from: event.envelope.actor.agent_id.clone(),
                        to: Some(hand_over.to.clone()),
                        at: time(event.envelope.at),
                        text: brief.clone(),
                        rows: rows.clone(),
                    },
                    Some(event.hold.unwrap_or_default()),
                )),
                HandOver::Taken { .. } => None,
            },
            WorkContent::Import(import) => import.brief.as_ref().map(|brief| {
                let brief = Brief {
                    from: brief.from.clone(),
                    to: brief.to.clone(),
                    at: time(brief.at),
                    text: brief.text.clone(),
                    rows: Vec::new(),
                };
                (brief, None)
            }),
            _ => None,
        })
}

/// `brief of <from> to <to>, <at>`; without `to` when it was for nobody in particular.
pub(crate) fn brief_head(brief: &Brief) -> String {
    let to = brief.to.as_ref().map_or_default(|to| format!(" to {to}"));
    format!("brief of {}{to}, {}", brief.from, brief.at)
}

pub(crate) fn list(found: &Found) -> &[WorkRow] {
    found
        .work
        .opening()
        .map_or(&[], |(_, opening)| opening.list.as_slice())
}

/// Where the rows of a list stand: as the last draft says, or as a hand-over after it says. That one names the rows that are left
/// and no proof, so a row it does not name and the draft did not finish is done without one. The number of a draft from a database put back from a
/// copy can be higher than that of a later hand-over, so the time counts too.
pub(crate) fn states(
    list: &[WorkRow],
    draft: Option<&(Draft, Vec<RowOutcome>)>,
    handed: Option<&(Brief, Option<u32>)>,
) -> Vec<RowOutcome> {
    let saved = draft.map_or(&[][..], |(_, states)| states.as_slice());
    let later = handed.filter(|(brief, hold)| {
        hold.is_some_and(|hold| {
            draft.is_none_or(|(draft, _)| draft.number <= hold || draft.at < brief.at)
        })
    });
    let Some((brief, _)) = later else {
        return saved.to_vec();
    };
    let left: HashSet<&str> = brief.rows.iter().map(String::as_str).collect();
    let saved: HashMap<&str, &RowOutcome> =
        saved.iter().map(|row| (row.id.as_str(), row)).collect();
    list.iter()
        .map(|row| {
            let is_left = left.contains(row.id.as_str());
            saved
                .get(row.id.as_str())
                .filter(|saved| (saved.state == RowState::Open) == is_left)
                .map_or_else(
                    || RowOutcome {
                        id: row.id.clone(),
                        state: if is_left {
                            RowState::Open
                        } else {
                            RowState::Done
                        },
                        proof: None,
                        to: None,
                        reason: None,
                    },
                    |saved| (*saved).clone(),
                )
        })
        .collect()
}

/// The rows of `list` that `states` does not call done or not applicable.
pub(crate) fn left(list: &[WorkRow], states: &[RowOutcome]) -> Vec<String> {
    let states: HashMap<&str, RowState> = states
        .iter()
        .map(|row| (row.id.as_str(), row.state))
        .collect();
    list.iter()
        .filter(|row| matches!(states.get(row.id.as_str()), None | Some(RowState::Open)))
        .map(|row| row.id.clone())
        .collect()
}

pub(crate) fn count(list: &[WorkRow], states: &[RowOutcome]) -> Option<RowCount> {
    let of = |state: RowState| states.iter().filter(|row| row.state == state).count();
    let (done, not_applicable, deferred, dropped) = (
        of(RowState::Done),
        of(RowState::NotApplicable),
        of(RowState::Deferred),
        of(RowState::Dropped),
    );
    (!list.is_empty()).then(|| RowCount {
        all: list.len(),
        done,
        not_applicable,
        deferred,
        dropped,
        open: list
            .len()
            .saturating_sub(done + not_applicable + deferred + dropped),
    })
}

pub(crate) fn say_open(report: &super::report::WorkOpenReport, done: &str) {
    crate::say!(
        false,
        "{done} {}  {} ({}){}",
        report.id,
        report.title,
        report.kind.as_str(),
        match report.hold {
            Some(hold) if report.this_folder_alone => format!(
                ". You hold it (number {hold}); no server keeps it, so it is known in this folder alone"
            ),
            Some(hold) => format!(". You hold it (number {hold})"),
            None if done == "opened" => ". Nobody holds it".to_string(),
            None => ". You do not hold it".to_string(),
        }
    );
    if let Some(rows) = &report.rows {
        crate::say!(
            false,
            "rows after {}: {} open, {} changed{}",
            rows.names(),
            rows.open,
            rows.changed,
            match rows.cannot_be_told {
                0 => String::new(),
                rows => format!(
                    "; {rows} finished ones have no version, so canon cannot tell whether they changed and left them out"
                ),
            }
        );
    }
    if !report.not_verified.is_empty() {
        crate::say!(
            false,
            "nobody could look whether these are there, since this server does not have their repository: {}",
            report.not_verified.join(", ")
        );
    }
    if !report.unverified_directives.is_empty() {
        crate::say!(
            false,
            "unverified directives (verifier unavailable): {}",
            report.unverified_directives.join(", ")
        );
    }
    for held in &report.shown {
        crate::say!(
            false,
            "see also {}. Shared: {}",
            text(&held.work),
            held.shared.join("; ")
        );
    }
    if let Some(same) = &report.same_words {
        for work in &same.works {
            crate::say!(
                false,
                "see also {}. The same words: {}",
                text(work),
                same.words.join(" ")
            );
        }
        if let Some(more) = same.more {
            crate::say!(
                false,
                "{more} more with these words: `canon works search` shows them"
            );
        }
    }
    for out in &report.not_compared {
        crate::say!(
            false,
            "not compared: {}{}: {}",
            out.repository,
            out.source
                .as_ref()
                .or(out.work.as_ref())
                .map_or_default(|part| format!(", {part}")),
            out.reason
        );
    }
    for repository in &report.private_overlap_in {
        crate::say!(
            false,
            "{repository} has a private work about the same thing; whoever may write there can say more"
        );
    }
    if let Some(closed) = report.closed_repositories {
        crate::say!(
            false,
            "{closed} repositories you may not read{}{}",
            if report.overlap_there {
                "; one of them has a work about the same thing"
            } else {
                ""
            },
            report
                .not_compared_there
                .map_or_default(|count| format!("; {count} part(s) of them were not compared"))
        );
    }
}
