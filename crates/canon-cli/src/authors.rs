//! `authors.jsonl` (0.56, `canon-0-56-self-approval`): who wrote a change's brief.
//!
//! `canon changes create` and `canon briefs attribute <id>` append one line `{actor, session, digest, at}` to
//! `.canon/changes/<slug>/authors.jsonl`, beside `brief.md`: the actor and session that wrote the brief, the digest of its
//! contract ([`crate::brief_bind::bind`]) and the time. The file is outside the brief, so
//! recording an author never moves it. Records only accumulate: a later author removes no earlier one, so every session that wrote any version of the brief
//! stays excluded from approving it under a delegation ([`crate::delegation::check`], `SELF_APPROVAL`). A brief for whose
//! contract no record stands ([`stands`]) is `UNATTRIBUTED`: it was edited without `canon briefs attribute`.
//!
//! `canon briefs attribute` appends only when the last record no longer stands, so it can run again at no cost;
//! `canon briefs check` never writes it.

use std::path::{Path, PathBuf};

use canon_model::server::SESSION_ORIGIN_ENV;
use canon_model::{Actor, ChangeId, Review, SessionId, SessionOrigin, paths};
use chrono::{DateTime, SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use canon_ingest::contract::Standing;

use crate::brief_bind::Judge;
use crate::cli_error::{CliError, CliErrorExt as _};

/// The file's name, in the directory of the brief.
pub const FILE: &str = "authors.jsonl";
/// The command that records an author.
pub const COMMAND: &str = "canon briefs attribute";

/// One author record: who wrote which text of the brief, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
    pub actor: String,
    pub session: String,
    /// The digest of the brief's contract the author left (`sha256:<hex>`); of the whole file in a record of 0.61.
    pub digest: String,
    /// RFC 3339, to the second, UTC.
    pub at: String,
}

impl Author {
    /// The record as a human reads it in a refusal.
    pub fn describe(&self) -> String {
        format!(
            "actor `{}` in session `{}` wrote the brief at {} (digest {})",
            self.actor, self.session, self.at, self.digest
        )
    }

    /// Whether the record was made no later than `at`. One whose time does not read counts as made by then: who wrote the
    /// brief is never told in the reviewer's favor.
    pub fn written_by(&self, at: DateTime<Utc>) -> bool {
        self.at
            .parse::<DateTime<Utc>>()
            .ok()
            .is_none_or(|written| written <= at)
    }
}

/// The file of `change` under `repo`.
pub fn path(repo: &Path, change: &ChangeId) -> PathBuf {
    repo.join(paths::CHANGES_DIR)
        .join(change.as_str())
        .join(FILE)
}

/// The file of `change`, relative to the repo, as a message names it.
pub fn relative(change: &ChangeId) -> String {
    format!("{}/{}/{FILE}", paths::CHANGES_DIR, change.as_str())
}

/// The file of `change` as a hint names it.
fn kept(change: &ChangeId) -> String {
    let file = relative(change);
    crate::served::place(&format!("`{file}`"), &file).into_owned()
}

/// What recovers from line `line` of the file of `change` that does not parse: `canon briefs attribute` cannot repair it.
pub fn repair_hint(change: &ChangeId, line: usize) -> String {
    format!(
        "fix or remove line {line} of {} (a merge conflict marker or a truncated write), then run the call again; `{COMMAND}` cannot repair it, and a line that names no author gives none the right to approve",
        kept(change)
    )
}

/// What recovers from an `authors.jsonl` that cannot be read as UTF-8 text (invalid UTF-8, a directory, permissions).
pub fn file_repair_hint(change: &ChangeId) -> String {
    crate::served::operators(&format!(
        "repair or replace {} so it is a readable UTF-8 JSONL file, then run the call again; `{COMMAND}` cannot repair unreadable bytes",
        kept(change)
    ))
    .into_owned()
}

/// What recovers when no author record stands for the brief.
pub fn attribute_hint(change: &ChangeId) -> String {
    format!(
        "run `{COMMAND} {} --actor <planner id> --session <its session>` after editing the brief",
        change.as_str()
    )
}

/// What `authors.jsonl` of a change holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Records {
    /// The records that parse, oldest first.
    pub list: Vec<Author>,
    /// The 1-based number of the first line that is no record (a merge conflict, a truncated write): an author may be lost with it, so
    /// a delegated approval is refused until the line is fixed or removed.
    pub bad_line: Option<usize>,
    /// A non-NotFound error while reading `authors.jsonl` (such as invalid UTF-8 or a directory): an author may be lost with it, so
    /// callers must surface a file-repair hint rather than treating the file as absent.
    pub read_error: Option<String>,
}

impl Records {
    /// Why the file may have lost an author, which `canon briefs attribute` cannot repair; `None` when every line reads.
    pub fn corrupt(&self) -> Option<AttributionIssue> {
        self.read_error
            .clone()
            .map(AttributionIssue::ReadError)
            .or_else(|| self.bad_line.map(AttributionIssue::BadLine))
    }
}

/// Why a brief lacks a clean author record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttributionIssue {
    ReadError(String),
    BadLine(usize),
    Missing,
}

impl AttributionIssue {
    /// Human-readable reason naming the file, line, or digest.
    pub fn message(&self, change: &ChangeId, digest: &str) -> String {
        match self {
            Self::ReadError(err) => format!(
                "`{}` cannot be read as UTF-8 author records ({err}), so an author may be lost with it",
                relative(change)
            ),
            Self::BadLine(line) => format!(
                "line {line} of `{}` does not parse as an author record, so an author may be lost with it",
                relative(change)
            ),
            Self::Missing => format!(
                "no author record of the change carries the brief as it is now ({digest}): it was edited without `{COMMAND}`, or the change has none yet"
            ),
        }
    }

    /// Actionable recovery hint for the issue (never suggests `briefs attribute` for corrupt/unreadable files).
    pub fn hint(&self, change: &ChangeId) -> String {
        match self {
            Self::ReadError(_) => file_repair_hint(change),
            Self::BadLine(line) => repair_hint(change, *line),
            Self::Missing => attribute_hint(change),
        }
    }
}

/// The records of `change`, beside the brief canon reads for it (a live change's before an archived one's); empty only when the
/// file is absent (`NotFound`).
pub fn read(repo: &Path, change: &ChangeId) -> Records {
    let file = crate::brief::canon_brief(repo, change)
        .map_or_else(|| path(repo, change), |brief| brief.with_file_name(FILE));
    let text = canon_store::eio::read_to_string(file);
    match text {
        Ok(text) => {
            let mut records = Records::default();
            for (index, line) in text.lines().enumerate() {
                match serde_json::from_str(line) {
                    Ok(author) => records.list.push(author),
                    Err(_) => {
                        records.bad_line.get_or_insert(index + 1);
                    }
                }
            }
            records
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Records::default(),
        Err(e) => Records {
            read_error: Some(e.to_string()),
            ..Records::default()
        },
    }
}

/// Returns the attribution issue for `change`, or `None` when `authors.jsonl` parses cleanly and a record stands for the
/// brief `text`.
pub fn check_attribution(
    repo: &Path,
    change: &ChangeId,
    judge: &Judge,
    text: &str,
) -> Option<AttributionIssue> {
    let records = read(repo, change);
    records
        .corrupt()
        .or_else(|| (!stands(&records.list, judge, text)).then_some(AttributionIssue::Missing))
}

/// The first record whose session matches `sessions`, or — when either side lacks a non-empty session — whose actor is one of `actors`.
///
/// Distinct non-empty sessions under the same actor id are treated as independent (subagent cross-review), while matching sessions always collide.
pub fn matching<'a>(
    records: impl IntoIterator<Item = &'a Author>,
    actors: &[&str],
    sessions: &[&str],
) -> Option<&'a Author> {
    let caller_sessions: Vec<&str> = sessions
        .iter()
        .copied()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    records.into_iter().find(|record| {
        let record_session = record.session.trim();
        if !record_session.is_empty() && !caller_sessions.is_empty() {
            caller_sessions.contains(&record_session)
        } else {
            actors.contains(&record.actor.as_str())
                || (!record_session.is_empty() && caller_sessions.contains(&record_session))
        }
    })
}

/// The first record that names who made `review`: its reviewer, the actor that recorded it, or that actor's session.
pub fn of_reviewer<'a>(
    records: impl IntoIterator<Item = &'a Author>,
    review: &Review,
) -> Option<&'a Author> {
    let actor = &review.envelope.actor;
    let session = actor.session_id.as_ref().map(SessionId::as_str);
    matching(
        records,
        &[review.reviewer.as_str(), actor.agent_id.as_str()],
        session.as_slice(),
    )
}

/// Whether a record stands for the brief `text`: its author wrote the contract it has now. The newest is asked first,
/// so history is read only when none of the records matches the file.
pub fn stands(records: &[Author], judge: &Judge, text: &str) -> bool {
    records
        .iter()
        .rev()
        .any(|record| holds(record, judge, text))
}

fn holds(record: &Author, judge: &Judge, text: &str) -> bool {
    matches!(
        judge.standing(&record.digest, None, text),
        Standing::Stands { .. }
    )
}

/// Appends `author` to the file of `change`; the file is replaced whole through a temporary name, so a failed write leaves the old one.
pub fn append(repo: &Path, change: &ChangeId, author: &Author) -> std::io::Result<()> {
    let target = path(repo, change);
    let mut text = canon_store::eio::read_to_string(&target).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&serde_json::to_string(author).map_err(std::io::Error::other)?);
    text.push('\n');
    let temp = target.with_file_name(format!("{FILE}.tmp"));
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// A new record for the brief at `digest`, written now.
pub fn record(actor: &str, session: &str, digest: &str) -> Author {
    Author {
        actor: actor.to_string(),
        session: session.to_string(),
        digest: digest.to_string(),
        at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
    }
}

/// The argument checks of `canon changes create` and `canon briefs attribute` that need no state: the author's actor is one word, since
/// the author record is compared with the approving actor, and the session resolves ([`resolve_session`]). The actor is required by the
/// catalog (also from `CANON_ACTOR`); the session is required here, since a harness variable may fill it.
pub(crate) fn check_arguments(
    actor: Option<&str>,
    session: Option<&canon_model::SessionId>,
) -> Result<(), CliError> {
    let actor = actor.unwrap_or_default().trim();
    if !actor.is_empty() && !crate::relay::is_token(actor) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "--actor must be one word: the author record is compared with the approving actor",
        )
        .reason("VALIDATOR")
        .field("/actor")
        .hint(atip::Hint::text(
            "use your unit's actor id, without spaces, parentheses or quotes",
        )));
    }
    resolve_session(session, SessionUse::Author).map(|_| ())
}

/// The environment variable that fills `--session`.
pub const SESSION_ENV: &str = "CANON_SESSION";
/// The harness variables that name the session canon runs under, in the order they are read: the first one that is set (not blank) wins.
pub const HARNESS_SESSION_ENV: [&str; 3] = [
    "PI_SESSION_ID",
    "CLAUDE_SESSION_ID",
    "ANTIGRAVITY_CONVERSATION_ID",
];

/// The session the environment names: canon's own variable, else the harness's.
pub(crate) fn session_of_environment() -> Option<String> {
    std::env::var(SESSION_ENV)
        .ok()
        .map(|session| session.trim().to_string())
        .filter(|session| !session.is_empty())
        .or_else(|| harness_session().map(|(_, session)| session))
}

/// The harness variable that is set, and its value.
fn harness_session() -> Option<(&'static str, String)> {
    HARNESS_SESSION_ENV.iter().find_map(|name| {
        let value = std::env::var(name).ok()?;
        let value = value.trim();
        (!value.is_empty()).then(|| (*name, value.to_string()))
    })
}

/// What a session is asked for, which names the next step when there is none: the three commands that resolve it say different things.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionUse {
    /// `canon changes create` and `canon briefs attribute`: the author of a brief.
    Author,
    /// `canon briefs approve --delegated`: the approver.
    Approval,
    /// `canon reviews brief`: the reviewer of a plan.
    PlanReview,
    /// `canon workflows done|skip|judge|verify` (0.58): the writer of a workflow event.
    WorkflowEvent,
}

impl SessionUse {
    fn hint(self) -> String {
        match self {
            Self::Author | Self::Approval => "give the session id of your harness session: a delegated approval is refused to the session of any author record".to_string(),
            Self::PlanReview => format!("give the reviewer's own session id: a delegated approval compares it with the sessions that wrote the brief (SELF_REVIEW). A reviewer started as a child process of another harness inherits that harness's session variables: clear them (`env -u {} -u {SESSION_ENV}`) and pass --session <your session id>", HARNESS_SESSION_ENV.join(" -u ")),
            Self::WorkflowEvent => "give the session id of your harness session: a step's verification is refused to the session that recorded it done (WORKFLOW_SELF_VERIFY)".to_string(),
        }
    }
}

/// A session and how canon knows it ([`SessionOrigin`]; `None`: a canon server was not told).
#[derive(Debug, Clone)]
pub(crate) struct Session {
    pub id: canon_model::SessionId,
    pub origin: Option<SessionOrigin>,
}

impl Session {
    /// `actor` in this session: the one way a resolved session gets into a record.
    pub fn attribute(self, actor: Actor) -> Actor {
        actor.with_session(self.id).with_session_origin(self.origin)
    }
}

/// How this process knows the session `id`: the harness names it, or the caller alone does.
pub(crate) fn caller_origin(id: &str) -> SessionOrigin {
    match harness_session() {
        Some((_, named)) if named == id => SessionOrigin::Harness,
        _ => SessionOrigin::Declared,
    }
}

/// [`caller_origin`], or on a canon server, whose canon runs under no harness, what the client of the call said: it
/// speaks of the session of its header ([`SESSION_ENV`] here), and any other one the call names is the caller's own.
fn origin_of(id: &str) -> Option<SessionOrigin> {
    if !crate::served::served() {
        return Some(caller_origin(id));
    }
    if std::env::var(SESSION_ENV).is_ok_and(|told| told == id) {
        return SessionOrigin::parse(&std::env::var(SESSION_ORIGIN_ENV).ok()?);
    }
    Some(SessionOrigin::Declared)
}

/// Resolves an optional session (0.58): `explicit` (`--session`, else `CANON_SESSION`), else the session the harness names
/// ([`HARNESS_SESSION_ENV`]). An explicit session that differs from the harness's is refused (`INPUT_INVALID` / `VALIDATOR`);
/// when neither is set, returns `Ok(None)`.
pub(crate) fn resolve_optional_session(
    explicit: Option<&canon_model::SessionId>,
) -> Result<Option<Session>, CliError> {
    let harness = harness_session();
    let id = match (explicit, harness) {
        (Some(given), Some((name, value))) if given.as_str() != value => return Err(crate::cli_error::refused("INPUT_INVALID", format!("--session (or {SESSION_ENV}) names another session than {name}, the session this harness runs under")).reason("VALIDATOR").field("/session")
            .hint(atip::Hint::text(format!("drop --session and {SESSION_ENV} and let {name} fill it, or unset {name} when this really is another session")))),
        (Some(given), _) => given.clone(),
        (None, Some((name, value))) => canon_model::SessionId::parse(value).map_err(|_unparsed| {
            crate::cli_error::refused("INPUT_INVALID", format!("{name} is not a session id canon accepts")).reason("VALIDATOR").field("/session")
                .hint(atip::Hint::text(format!("pass --session <your session id>, or fix {name}")))
        })?,
        (None, None) => return Ok(None),
    };
    let origin = origin_of(id.as_str());
    Ok(Some(Session { id, origin }))
}

/// The session a call records or approves as (0.56): `explicit` (`--session`, else `CANON_SESSION`), else the session the harness names
/// ([`HARNESS_SESSION_ENV`]). An explicit session that differs from the harness's is refused, so a session cannot record under another
/// session's id by mistake; with neither the call is refused too.
pub(crate) fn resolve_session(
    explicit: Option<&canon_model::SessionId>,
    purpose: SessionUse,
) -> Result<Session, CliError> {
    match resolve_optional_session(explicit)? {
        Some(session) => Ok(session),
        None => Err(crate::cli_error::refused("INPUT_INVALID", format!("a session is required: pass --session <your session id>, set {SESSION_ENV}, or run under a harness that sets {}", HARNESS_SESSION_ENV.join(", "))).reason("VALIDATOR").field("/session")
            .hint(atip::Hint::text(purpose.hint()))),
    }
}

/// [`resolve_session`] for a call whose arguments `validators::check` already checked: the session as text. A refusal here is a caller that
/// skipped the check, which would record an empty session: it fails in debug builds (the tests), and records nothing a delegation could read.
pub(crate) fn session_of(explicit: Option<&canon_model::SessionId>) -> String {
    match resolve_session(explicit, SessionUse::Author) {
        Ok(session) => session.id.to_string(),
        Err(refused) => {
            debug_assert!(
                false,
                "`session_of` is for calls whose arguments were checked: {}",
                refused.message()
            );
            String::new()
        }
    }
}

/// What `canon briefs attribute` reports.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AttributeReport<'a> {
    /// The item's id: the change's slug.
    pub id: &'a str,
    pub change: &'a str,
    /// The brief, relative to the repo.
    pub brief: &'a str,
    /// The digest of the brief's contract.
    pub digest: &'a str,
    pub actor: &'a str,
    pub session: &'a str,
    /// Whether this call appended a record (`false`: the last record still stands).
    pub recorded: bool,
    /// How many author records the change has now.
    pub authors: usize,
}

impl crate::reports::Report for AttributeReport<'_> {}

/// `canon briefs attribute [<change>]` as `actor` and `session` (already checked by [`check_arguments`]).
pub fn run_attribute(
    repo: &Path,
    requested: Option<&ChangeId>,
    actor: &str,
    session: &str,
    json: bool,
) -> u8 {
    let repo = crate::context::resolve_repo_root(repo);
    let command = "canon briefs attribute";
    let (change, brief) = match crate::brief_check::resolve_change(&repo, requested) {
        Ok(found) => found,
        Err(e) => return e.emit(command, json),
    };
    let text = match canon_store::eio::read_to_string(&brief) {
        Ok(text) => text,
        Err(e) => {
            return crate::read_cause::brief_read_error(
                &e,
                format!("cannot read `{}`: {e}", brief.display()),
            )
            .hint(atip::Hint::text(crate::served::operators(
                "check that brief.md is a readable UTF-8 file, then run the command again",
            )))
            .emit(command, json);
        }
    };
    let (digest, judge) = match crate::brief_bind::bind(&repo, &text)
        .and_then(|(digest, _)| Ok((digest, Judge::new(&repo, &change)?)))
    {
        Ok(bound) => bound,
        Err(e) => return e.emit(command, json),
    };
    let mut records = read(&repo, &change).list;
    let recorded = records
        .last()
        .is_none_or(|last| !holds(last, &judge, &text));
    if recorded {
        let author = record(actor, session, &digest);
        if let Err(e) = append(&repo, &change, &author) {
            return crate::cli_error::failed(
                "WRITE_FAILED",
                format!("failed to write `{}`: {e}", path(&repo, &change).display()),
            )
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit(command, json);
        }
        records.push(author);
    }
    let rel = brief
        .strip_prefix(&repo)
        .unwrap_or(&brief)
        .display()
        .to_string();
    let named = crate::served::named(&rel, || format!("the brief of `{}`", change.as_str()));
    if recorded {
        crate::say!(
            json,
            "{command}: recorded `{actor}` as an author of {named}"
        );
    } else {
        crate::json_out::mark_unchanged();
        crate::say!(
            json,
            "{command}: {named} is already attributed at {digest}; nothing written"
        );
    }
    crate::next::finish(
        &repo,
        "briefs attribute",
        &crate::next::Scope::Change(change.as_str().to_string()),
        false,
        json,
        &AttributeReport {
            id: change.as_str(),
            change: change.as_str(),
            brief: &rel,
            digest: &digest,
            actor,
            session,
            recorded,
            authors: records.len(),
        },
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn author(actor: &str, session: &str, digest: &str) -> Author {
        Author {
            actor: actor.into(),
            session: session.into(),
            digest: digest.into(),
            at: "2026-12-15T00:00:00Z".into(),
        }
    }

    #[test]
    fn the_actor_or_the_session_matches() {
        let records = [
            author("a1", "s1", "sha256:x"),
            author("p2", "s2", "sha256:y"),
        ];
        // Distinct non-empty sessions under the same actor id are treated as independent (subagent cross-review).
        assert!(matching(&records, &["a1"], &["s9"]).is_none());
        assert!(matching(&records, &["r3", "p2"], &["s3"]).is_none());
        // Matching session always collides, even under a different actor id.
        assert_eq!(
            matching(&records, &["o2"], &["s2"]).map(|r| r.actor.as_str()),
            Some("p2")
        );
        // When either side lacks a non-empty session, actor match applies.
        assert_eq!(
            matching(&records, &["a1"], &[]).map(|r| r.session.as_str()),
            Some("s1")
        );
        assert_eq!(
            matching(&records, &["r3", "p2"], &[""]).map(|r| r.actor.as_str()),
            Some("p2")
        );
        let sessionless = [author("a1", "", "sha256:x")];
        assert_eq!(
            matching(&sessionless, &["a1"], &["s9"]).map(|r| r.actor.as_str()),
            Some("a1")
        );
        assert!(matching(&records, &["o2"], &["s3"]).is_none());
    }

    #[test]
    fn a_line_that_is_no_record_is_named_and_the_rest_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let change = ChangeId::parse("a").unwrap();
        std::fs::create_dir_all(dir.path().join(".canon/changes/a")).unwrap();
        let good = serde_json::to_string(&author("a1", "s1", "sha256:x")).unwrap();
        std::fs::write(
            path(dir.path(), &change),
            format!("{good}\n<<<<<<< HEAD\n{good}\n"),
        )
        .unwrap();
        let records = read(dir.path(), &change);
        assert_eq!((records.list.len(), records.bad_line), (2, Some(2)));
    }
}
