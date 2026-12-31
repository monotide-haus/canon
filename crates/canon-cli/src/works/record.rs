//! Writing the events of a work, and the lines about items and directives.
//!
//! A repeat after a lost answer carries the same key. The ids of what a call records come from the key ([`Ids`]), so what an
//! earlier call left is found in the records themselves, whatever became of the database.

use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::work_event::WorkState;
use canon_model::{
    Actor, CanonRecord, DirectiveContent, DirectiveEvent, DirectiveEventId, Envelope, ItemContent,
    ItemEvent, ItemEventId, RoleId, SessionId, Sha, WorkContent, WorkEvent, WorkEventId, WorkId,
    layout, paths,
};
use canon_store::git::{GitCall, GitError};
use chrono::{DateTime, Utc};
use rusqlite::OptionalExtension as _;
use sha2::{Digest as _, Sha256};

use super::hold::Caller;
use super::place::Place;
use crate::cli_error::{CliError, refused};

/// Why the events of a work cannot be written: nobody else would ever see them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{why}")]
pub struct Ignored {
    why: String,
    /// What to do about it.
    pub hint: String,
}

/// Refuses a write to the work `work` when git would ignore its events. A server commits what is in its folder whatever a rule
/// says, and outside git nothing is ignored.
///
/// # Errors
/// Git ignores them, or cannot say.
pub fn refuse_ignored(repo: &Path, work: &str) -> Result<(), Ignored> {
    let event = format!(
        "{}/kind={}/{}/event.json",
        paths::LEDGER_DIR,
        RecordKind::WorkEvent.as_str(),
        layout::work_folder(work)
    );
    refuse_ignored_file(
        repo,
        &event,
        "the events of the works",
        paths::WORK_EVENTS_KEPT,
    )
}

/// [`refuse_ignored`] for the file `event`, one of `what`; `kept` is the line that keeps their kind in git.
fn refuse_ignored_file(repo: &Path, event: &str, what: &str, kept: &str) -> Result<(), Ignored> {
    if crate::served::served() {
        return Ok(());
    }
    let answer = match GitCall::new(repo)
        .args(["check-ignore", "-v", "-z", "--stdin"])
        .stdin(event.as_bytes())
        .run()
    {
        Ok(answer) => answer,
        // no rule meets it
        Err(GitError::Exit { code: Some(1), .. }) => return Ok(()),
        Err(GitError::Exit { stderr, .. })
            if String::from_utf8_lossy(&stderr).contains("not a git repository") =>
        {
            return Ok(());
        }
        Err(error) => {
            return Err(Ignored {
                why: format!("git cannot say whether it ignores {what}: {error}"),
                hint: "make `git status` work in this folder, then run this again".to_string(),
            });
        }
    };
    // <file>, <line>, <pattern>, <path>; the pattern is the rule that decides, which may be one that brings the path back
    let said = String::from_utf8_lossy(&answer.stdout);
    let mut said = said.split('\0');
    let (file, line, pattern) = (said.next(), said.next(), said.next());
    let (Some(file), Some(line), Some(pattern)) = (file, line, pattern) else {
        return Ok(());
    };
    if pattern.starts_with('!') {
        return Ok(());
    }
    let hint = if pattern == paths::LEDGER_IGNORED {
        format!(
            "add the line `{kept}` to `.gitignore` below that one, or let `canon migrate` do it, then run this again"
        )
    } else {
        format!(
            "take the rule `{pattern}` out of `{file}`, or let it leave `{}/` alone, then run this again",
            paths::LEDGER_DIR
        )
    };
    Err(Ignored {
        why: format!(
            "git ignores {what} by the rule `{pattern}` (`{file}` line {line}), so nobody else would see this one"
        ),
        hint,
    })
}

fn id_of_key(repository: &str, key: &str, of: &[&str]) -> ulid::Ulid {
    let mut hash = Sha256::new();
    for part in [repository, key].iter().chain(of) {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.finalize()[..16]);
    ulid::Ulid::from_bytes(bytes)
}

const OF_WORK: &[&str] = &["work"];

/// The id of a work, in small letters as the name of its folder is written.
fn written(id: ulid::Ulid) -> String {
    id.to_string().to_ascii_lowercase()
}

/// The id of the work that `key` opens in `repository`, for a caller that has to know it before the work is open.
pub(crate) fn work_of_key(repository: &str, key: &str) -> String {
    written(id_of_key(repository, key, OF_WORK))
}

/// Where the ids of what a call records come from: its key and what it asks for, or chance.
#[derive(Debug, Clone)]
pub(crate) struct Ids<'a> {
    repository: String,
    key: Option<&'a str>,
    /// The digest of what the call asks for.
    asked: String,
}

impl<'a> Ids<'a> {
    /// `asked` is what of the call is the same in a repeat of it.
    pub(crate) fn of(place: &Place, key: Option<&'a str>, asked: &serde_json::Value) -> Ids<'a> {
        Ids {
            repository: place.here.clone(),
            key,
            asked: canon_model::sha256_hex(asked.to_string()),
        }
    }

    fn id(&self, of: &[&str]) -> ulid::Ulid {
        self.key
            .map_or_else(ulid::Ulid::new, |key| id_of_key(&self.repository, key, of))
    }

    /// The id of a work that is opened without one. It comes from the key alone, so a key that opened another work is known even
    /// when the database was lost.
    pub(crate) fn work(&self) -> Result<WorkId, CliError> {
        WorkId::parse(written(self.id(OF_WORK)))
            .map_err(|error| crate::cli_error::failed("INTERNAL", error.to_string()))
    }

    /// The id of the event the call records at `place`, from 0.
    pub(crate) fn event(&self, place: usize) -> Result<WorkEventId, CliError> {
        self.event_of(&self.asked, place)
    }

    /// The id of the line about an item the call records.
    pub(crate) fn item_event(&self) -> Result<ItemEventId, CliError> {
        ItemEventId::parse(self.id(&["item event", &self.asked]).to_string())
            .map_err(|error| crate::cli_error::failed("INTERNAL", error.to_string()))
    }

    /// The id of the line about a directive the call records.
    pub(crate) fn directive_event(&self) -> Result<DirectiveEventId, CliError> {
        DirectiveEventId::parse(self.id(&["directive event", &self.asked]).to_string())
            .map_err(|error| crate::cli_error::failed("INTERNAL", error.to_string()))
    }

    fn event_of(&self, asked: &str, place: usize) -> Result<WorkEventId, CliError> {
        WorkEventId::parse(self.id(&["event", asked, &place.to_string()]).to_string())
            .map_err(|error| crate::cli_error::failed("INTERNAL", error.to_string()))
    }
}

pub(crate) fn key_conflict(key: &str) -> CliError {
    refused(
        "IDEMPOTENCY_KEY_CONFLICT",
        format!("the key `{key}` was used for another call; nothing was recorded"),
    )
    .field("/idempotencyKey")
    .hint(atip::Hint::text(
        "take a new key for a new call, and the same one only to repeat a call",
    ))
}

/// Whether an earlier call with this key recorded what this one asks for.
///
/// # Errors
/// `IDEMPOTENCY_KEY_CONFLICT` when the key recorded something else.
pub(crate) fn is_repeat(place: &Place, ids: &Ids<'_>) -> Result<bool, CliError> {
    let Some(key) = ids.key else {
        return Ok(false);
    };
    if place.repeat || work_of(place, ids)?.is_some() {
        return Ok(true);
    }
    let sql = |error: rusqlite::Error| super::place::db_error(&error.into());
    let conn = place.db.conn();
    let used_for: Option<String> = conn
        .prepare_cached("SELECT digest FROM request WHERE repository = ?1 AND key = ?2")
        .and_then(|mut used| {
            used.query_row([&place.here, key], |row| row.get(0))
                .optional()
        })
        .map_err(sql)?;
    if let Some(used_for) = used_for {
        // a call that was refused, or whose record was not kept, used up no key
        if used_for != ids.asked && recorded_in(place, ids.event_of(&used_for, 0)?)?.is_some() {
            return Err(key_conflict(key));
        }
    }
    Ok(false)
}

/// Notes what the key of this call is used for.
pub(crate) fn note_key(place: &Place, ids: &Ids<'_>) -> Result<(), CliError> {
    let Some(key) = ids.key else {
        return Ok(());
    };
    place
        .db
        .conn()
        .prepare_cached(
            "INSERT OR REPLACE INTO request (repository, key, digest) VALUES (?1, ?2, ?3)",
        )
        .and_then(|mut note| note.execute([&*place.here, key, &ids.asked]))
        .map(drop)
        .map_err(|error| super::place::db_error(&error.into()))
}

/// The work an earlier call with the same key recorded something of.
pub(crate) fn work_of(place: &Place, ids: &Ids<'_>) -> Result<Option<String>, CliError> {
    recorded_in(place, ids.event(0)?)
}

/// The work of this repository that has the event `event`.
fn recorded_in(place: &Place, event: WorkEventId) -> Result<Option<String>, CliError> {
    place
        .db
        .conn()
        .prepare_cached("SELECT work.id FROM event JOIN work ON work.key = event.work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1 AND event.id = ?2")
        .and_then(|mut work| {
            work.query_row([&place.here, &event.to_string()], |row| row.get(0))
                .optional()
        })
        .map_err(|error| super::place::db_error(&error.into()))
}

/// Who records, when, and under which rules.
#[derive(Debug)]
pub(crate) struct Recorder {
    actor: Actor,
    at: DateTime<Utc>,
    authority: String,
}

impl Recorder {
    pub(crate) fn new(repo: &Path, caller: &Caller, session: SessionId) -> Recorder {
        let role = crate::role::Role::current(None);
        let actor = match role.and_then(|role| RoleId::parse(role.as_str()).ok()) {
            Some(role) => Actor::new(&caller.actor, role),
            None => Actor::new_unattributed(&caller.actor),
        };
        Recorder {
            actor: actor.with_session(session),
            at: Utc::now(),
            authority: crate::authority::for_policy(repo),
        }
    }

    pub(crate) fn event(
        &self,
        id: WorkEventId,
        work: WorkId,
        seq: u32,
        hold: Option<u32>,
        content: WorkContent,
    ) -> WorkEvent {
        WorkEvent {
            envelope: Envelope::current(RecordKind::WorkEvent, self.at, self.actor.clone())
                .with_authority(self.authority.clone()),
            event_id: id,
            work_id: work,
            seq,
            hold,
            content,
        }
    }

    pub(crate) fn item_event(
        &self,
        id: ItemEventId,
        seq: u32,
        code_commit: Option<Sha>,
        content: ItemContent,
    ) -> ItemEvent {
        ItemEvent {
            envelope: Envelope::current(RecordKind::ItemEvent, self.at, self.actor.clone())
                .with_authority(self.authority.clone()),
            event_id: id,
            seq,
            code_commit,
            content,
        }
    }

    pub(crate) fn directive_event(
        &self,
        id: DirectiveEventId,
        directive: String,
        code_commit: Option<Sha>,
        content: DirectiveContent,
    ) -> DirectiveEvent {
        DirectiveEvent {
            envelope: Envelope::current(RecordKind::DirectiveEvent, self.at, self.actor.clone())
                .with_authority(self.authority.clone()),
            event_id: id,
            directive,
            code_commit,
            content,
        }
    }
}

fn not_kept() -> CliError {
    refused(
        "WORK_RECORD_CONFLICT",
        "the work is private, and nothing here keeps the events of private works",
    )
    .hint(atip::Hint::text(
        "run this on the server of the repository, with a backup folder in its settings",
    ))
}

/// Refuses a call whose events could not be recorded, before it writes anything.
pub(crate) fn require_writable(place: &Place, work: &str, private: bool) -> Result<(), CliError> {
    refuse_ignored(&place.repo, work).map_err(|ignored| {
        let why = ignored.to_string();
        refused("WORK_RECORD_CONFLICT", why).hint(atip::Hint::text(ignored.hint))
    })?;
    if private && place.private.is_none() {
        return Err(not_kept());
    }
    crate::write_mode::check_kinds_writable(
        &place.repo.join("canon.yaml"),
        &[RecordKind::WorkEvent],
    )
}

/// Records `events`, all of them or none, after [`require_writable`]. `private` is the state in which they found a private work:
/// the records then hold only a stand-in for each.
pub(crate) fn write(
    place: &Place,
    events: &[WorkEvent],
    private: Option<WorkState>,
) -> Result<(), CliError> {
    let store = crate::stores::open_store(&place.repo.join("canon.yaml"))
        .map_err(|error| crate::read_cause::store_cli_error(&error))?;
    let stand_ins;
    let asked = events;
    let events = match (private, &place.private) {
        (Some(before), Some(folder)) => {
            super::private::keep(folder, events)
                .map_err(|error| crate::write_mode::unwritable(folder, &error))?;
            stand_ins = super::private::stand_ins(events, before);
            &stand_ins
        }
        (Some(_), None) => return Err(not_kept()),
        (None, _) => events,
    };
    super::note::recorded(place.db.conn(), &place.here, asked)?;
    store.persist_many(events).map(drop).map_err(|error| {
        crate::cli_error::failed(
            "WRITE_FAILED",
            format!("the work could not be recorded: {error}; no record of this call is left"),
        )
        .hint(atip::Hint::text(crate::served::operators(
            "check that `.canon/ledger` is writable and has space, then run the command again",
        )))
    })
}

/// Records one line about an item, and tells whoever works on it.
pub(crate) fn write_line(place: &Place, line: &ItemEvent) -> Result<(), CliError> {
    persist_line(place, line)?;
    if place.served {
        super::notices::of_others(place, line)?;
    }
    Ok(())
}

/// Records one line about an item or a directive.
pub(crate) fn persist_line<L: CanonRecord + serde::Serialize>(
    place: &Place,
    line: &L,
) -> Result<(), CliError> {
    let config = place.repo.join("canon.yaml");
    let store = crate::stores::open_store(&config)
        .map_err(|error| crate::read_cause::store_cli_error(&error))?;
    store.persist(line).map_err(|error| {
        crate::cli_error::failed(
            "WRITE_FAILED",
            format!("the line could not be recorded: {error}; no record of this call is left"),
        )
        .hint(atip::Hint::text(crate::served::operators(
            "check that `.canon/ledger` is writable and has space, then run the command again",
        )))
    })?;
    Ok(())
}

/// What [`write_line`] is refused for before anything is written; a run asks once, before its first line.
pub(crate) fn check_line(place: &Place) -> Result<(), CliError> {
    check_line_of(
        place,
        RecordKind::ItemEvent,
        "the lines about items",
        paths::ITEM_EVENTS_KEPT,
    )
}

/// What [`persist_line`] of a line of `kind` is refused for. `what` names such lines, and `kept` is the line that keeps them in
/// git.
pub(crate) fn check_line_of(
    place: &Place,
    kind: RecordKind,
    what: &str,
    kept: &str,
) -> Result<(), CliError> {
    let file = format!("{}/kind={}/event.json", paths::LEDGER_DIR, kind.as_str());
    let ignored = refuse_ignored_file(&place.repo, &file, what, kept);
    ignored.map_err(|ignored| {
        let why = ignored.to_string();
        refused("WORK_RECORD_CONFLICT", why).hint(atip::Hint::text(ignored.hint))
    })?;
    let config = place.repo.join("canon.yaml");
    crate::write_mode::check_kinds_writable(&config, &[kind])
}
