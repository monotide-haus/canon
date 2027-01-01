//! Where a run finds the works: the database, the repositories it covers, and who calls.
//!
//! A server says it in [`WORKS_ENV`]. Without one the place is the repository alone, with a database of its own that git
//! ignores. Either way the run reads the records of its own repository first, so an answer knows every event in the folder.
//!
//! Without a server a run reads and checks on a copy of that database in memory. It goes on with the file ([`Place::settle`])
//! when every check has passed and it writes, so a refused call leaves nothing behind. A read has nothing to keep, unless its
//! session holds a work or lost one: that a holder is not silent, and that a former one was told, is known by the note alone
//! ([`Place::answered`]). So is what a holder was told of the items of its works ([`super::notices`]).

use std::cell::OnceCell;
use std::path::{Path, PathBuf};

use canon_model::SessionId;
use canon_model::files::canon_yaml::WorksSection;
use canon_model::works_place::{SeenSession, WORKS_ENV, WorksPlace};
use canon_store::git::GitCall;
use chrono::Utc;

use super::compare::Covered;
use super::db::{Db, DbError};
use super::hold::{self, Called, Caller};
use super::index::{IndexError, Indexed, index_with};
use super::items::{Items, LeftOut};
use super::{note, notices};
use crate::cli::AuthorArgs;
use crate::cli_error::{CliError, refused};
use crate::items::Lines;

/// Where a configured external decision verifier came from (#527).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DecisionVerifierSource {
    /// Operator-controlled `CANON_DECISION_VERIFIER` environment variable.
    Env(String),
    /// Repository `canon.yaml` `works.decision_verifier` setting (ignored on `canon-server`).
    RepoConfig(String),
}

/// What a run knows of the works.
#[derive(Debug)]
pub(crate) struct Place {
    pub(crate) repo: PathBuf,
    pub(crate) db: Db,
    /// The name of the repository in `repo`.
    pub(crate) here: String,
    /// Every repository there is, `here` among them.
    pub(crate) covered: Vec<Covered>,
    /// Whether a server keeps the holds for all.
    pub(crate) served: bool,
    /// The folder of the events of private works.
    pub(crate) private: Option<PathBuf>,
    /// After how many seconds without a call a hold is silent.
    pub(crate) silent_after: i64,
    /// Optional external decision verifier (HTTP URL template, file allowlist, or env command) for `decision:<ref>` (#527).
    pub(crate) decision_verifier: Option<DecisionVerifierSource>,
    /// Whether the server knows that an earlier call with the same key was recorded.
    pub(crate) repeat: bool,
    /// The sessions that called the server lately.
    seen: Vec<SeenSession>,
    /// Whether the server says that `db` holds the records of `here` as they are.
    is_current: bool,
    /// Whether `db` is a copy in memory. The keys of its rows are not those of the file.
    is_copy: bool,
    caller: Option<Caller>,
    /// What the caller was told by this run.
    told: Vec<String>,
    /// The items of `here`, as the run that entered read them ([`Place::enter`]).
    pub(crate) items: Items,
    /// The lines about the items of `here`, once a notice or a roadmap asked for them.
    pub(crate) lines: OnceCell<Option<Lines>>,
    /// Whether this run says what became of the items of the works its caller holds. `works open` and `works list` say
    /// nothing of it.
    tells_items: bool,
    /// Whether the call of `caller` has to be noted in the file.
    is_due: bool,
}

/// The refusal of a database that cannot be used.
pub(crate) fn db_error(error: &DbError) -> CliError {
    match error {
        DbError::Damaged(_) => refused("WORKS_DB_CORRUPT", error.to_string()).hint(
            atip::Hint::text(crate::served::or(
                "delete the file the message names, then run this again",
                "whoever runs the server deletes the file or puts its backup back",
            )),
        ),
        DbError::Busy | DbError::Sql(_) | DbError::File(_) => {
            refused("WORKS_DB_UNAVAILABLE", error.to_string()).hint(atip::Hint::text(
                crate::served::or(
                    "run the same command again in a moment; if it stays so, see that `.canon` is writable and has space",
                    "run the same command again in a moment; if it stays so, tell whoever runs the server",
                ),
            ))
        }
    }
}

impl From<DbError> for CliError {
    fn from(error: DbError) -> Self {
        db_error(&error)
    }
}

fn index_error(error: IndexError) -> CliError {
    match error {
        IndexError::Db(error) => db_error(&error),
        IndexError::Records(message) => crate::read_cause::repo_error(message),
        IndexError::Items(error) => error,
    }
}

/// Whether a server says where the works are.
pub(crate) fn is_told() -> bool {
    std::env::var_os(WORKS_ENV).is_some()
}

/// What the server said, when there is one.
fn told() -> Result<Option<WorksPlace>, CliError> {
    let Ok(text) = std::env::var(WORKS_ENV) else {
        return Ok(None);
    };
    serde_json::from_str(&text).map(Some).map_err(|error| {
        refused(
            "WORKS_DB_UNAVAILABLE",
            format!("the server of this repository says where the works are in a form this canon does not read: {error}"),
        )
    })
}

/// `works:` of the `canon.yaml` in `repo`.
fn settings(repo: &Path) -> Result<WorksSection, CliError> {
    let text = canon_store::eio::read_to_string(repo.join("canon.yaml")).map_err(|e| {
        crate::read_cause::config_error(format!("canon.yaml could not be read: {e}"))
    })?;
    let document = crate::one_answer::parse_config(&text)
        .map_err(|e| crate::read_cause::config_error(format!("canon.yaml is not YAML: {e}")))?;
    let section: Option<WorksSection> = document
        .get("works")
        .map(|section| serde_yaml::from_value(section.clone()))
        .transpose()
        .map_err(|e| {
            crate::read_cause::config_error(format!("canon.yaml `works:` is malformed: {e}"))
        })?
        .flatten();
    let section = section.unwrap_or_default();
    if !(1..=87_600).contains(&section.silent_after_hours) {
        return Err(crate::read_cause::config_error(
            "canon.yaml `works.silent_after_hours` is malformed: it is a number from 1 to 87600",
        ));
    }
    Ok(section)
}

/// The name of a repository that no server names and that came from nowhere. Its folder may be moved.
const UNNAMED: &str = "this repository";

/// The name of the repository in `repo` that no server names: `<owner>/<name>` of its `origin`, else [`UNNAMED`].
fn local_name(repo: &Path) -> String {
    let origin = GitCall::new(repo)
        .args(["config", "--get", "remote.origin.url"])
        .run()
        .map_or_default(|out| out.stdout_trimmed());
    let mut parts = origin
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .rsplit(['/', ':']);
    match (parts.next(), parts.next()) {
        (Some(name), Some(owner)) if !name.is_empty() && !owner.is_empty() => {
            format!("{owner}/{name}")
        }
        _ => UNNAMED.to_string(),
    }
}

/// The path of the database without reading or making one.
pub(crate) fn database(repo: &Path) -> Result<PathBuf, CliError> {
    Ok(told()?.map_or_else(
        || repo.join(canon_model::paths::WORKS_DB_FILE),
        |told| PathBuf::from(told.db),
    ))
}

impl Place {
    /// The place without reading a record; without a server on the file itself or, with `as_copy`, on a copy of it.
    fn open(repo: &Path, as_copy: bool) -> Result<Place, CliError> {
        let works_cfg = settings(repo)?;
        let silent_after = i64::from(works_cfg.silent_after_hours) * 3600;
        let env_verifier = std::env::var("CANON_DECISION_VERIFIER")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(DecisionVerifierSource::Env);
        let place = if let Some(told) = told()? {
            if told.asks {
                note::ask();
            }
            Place {
                repo: repo.to_path_buf(),
                db: Db::open(Path::new(&told.db))?,
                here: told.here,
                covered: told
                    .repositories
                    .into_iter()
                    .map(|repository| Covered {
                        name: repository.name,
                        readable: repository.readable,
                        writable: repository.writable,
                        without_code: repository.without_code,
                        not_ready: repository.not_ready,
                        path: repository.path.map(PathBuf::from),
                    })
                    .collect(),
                served: true,
                private: told.private.map(PathBuf::from),
                silent_after,
                decision_verifier: env_verifier,
                repeat: told.repeat,
                seen: told.seen,
                is_current: told.is_current,
                is_copy: false,
                caller: None,
                told: Vec::new(),
                items: Items::default(),
                lines: OnceCell::new(),
                tells_items: true,
                is_due: false,
            }
        } else {
            let here = local_name(repo);
            Place {
                repo: repo.to_path_buf(),
                db: if as_copy {
                    Db::copy_of_repository(repo, &here)?
                } else {
                    Db::of_repository(repo, &here)?
                },
                covered: vec![Covered {
                    name: here.clone(),
                    readable: true,
                    writable: true,
                    without_code: false,
                    not_ready: None,
                    path: Some(repo.to_path_buf()),
                }],
                here,
                served: false,
                private: None,
                silent_after,
                decision_verifier: env_verifier.or_else(|| {
                    works_cfg
                        .decision_verifier
                        .map(DecisionVerifierSource::RepoConfig)
                }),
                repeat: false,
                seen: Vec::new(),
                is_current: false,
                is_copy: as_copy,
                caller: None,
                told: Vec::new(),
                items: Items::default(),
                lines: OnceCell::new(),
                tells_items: true,
                is_due: false,
            }
        };
        Ok(place)
    }

    /// The place, with the records of this repository read and the call of `caller` noted. What `caller` has not been told yet
    /// is said as a warning.
    pub(crate) fn enter(repo: &Path, caller: Option<&Caller>) -> Result<Place, CliError> {
        Place::entered(repo, caller, true)
    }

    /// [`Self::enter`] for `works open` and `works list`, which say nothing of items.
    pub(crate) fn enter_without_items(
        repo: &Path,
        caller: Option<&Caller>,
    ) -> Result<Place, CliError> {
        Place::entered(repo, caller, false)
    }

    fn entered(repo: &Path, caller: Option<&Caller>, tells_items: bool) -> Result<Place, CliError> {
        let mut place = Place::open(repo, true)?;
        place.tells_items = tells_items;
        let (_, items) = place.read_records()?;
        place.caller = caller.cloned();
        place.note_call(&items)?;
        place.items = items;
        Ok(place)
    }

    fn note_call(&mut self, items: &Items) -> Result<(), CliError> {
        let Some(caller) = &self.caller else {
            return Ok(());
        };
        if self.tells_items {
            notices::of_caller(self, caller, items)?;
        }
        let called = if self.served {
            // a server says itself when each session called ([`Place::note_seen`]), and gives that time with an answer it kept
            Called {
                noted: false,
                told: hold::untold(self.db.conn(), caller)?,
            }
        } else {
            hold::called(self.db.conn(), caller, Utc::now())?
        };
        self.is_due = called.noted || !called.told.is_empty();
        for said in called.told {
            if !self.told.contains(&said) {
                crate::json_out::say(notices::warning_of(said.clone()));
                self.told.push(said);
            }
        }
        Ok(())
    }

    /// Goes on with the file, for a run that writes now and is not refused any more. Says whether the place was a copy until
    /// now: another run may have written since, so what decides is looked at again.
    pub(crate) fn settle(&mut self) -> Result<bool, CliError> {
        if !self.is_copy {
            return Ok(false);
        }
        self.db = Db::of_repository(&self.repo, &self.here)?;
        self.is_copy = false;
        let (_, items) = self.read_records()?;
        self.note_call(&items)?;
        self.items = items;
        Ok(true)
    }

    /// Ends a run that wrote nothing: the file is touched only when it has to know of the call.
    pub(crate) fn answered(&mut self) -> Result<(), CliError> {
        if self.is_due {
            self.settle()?;
        }
        Ok(())
    }

    /// The place, with the records of this repository read and its `items`, which the caller has read.
    pub(crate) fn with_items(
        repo: &Path,
        items: &Items,
        left_out: &[LeftOut],
    ) -> Result<Place, CliError> {
        let mut place = Place::open(repo, true)?;
        place.bring(items, left_out)?;
        Ok(place)
    }

    /// [`Self::enter`] with the `items` of the repository, which the caller has read.
    pub(crate) fn enter_with(
        repo: &Path,
        items: &Items,
        left_out: &[LeftOut],
        caller: &Caller,
    ) -> Result<Place, CliError> {
        let mut place = Place::with_items(repo, items, left_out)?;
        place.note_seen()?;
        place.caller = Some(caller.clone());
        place.note_call(items)?;
        Ok(place)
    }

    /// Whether this run told its caller something that is said once.
    pub(crate) fn has_told(&self) -> bool {
        !self.told.is_empty()
    }

    fn read_records(&mut self) -> Result<(Indexed, Items), CliError> {
        let (items, left_out) = Items::read_apart(&self.repo)?;
        let indexed = self.read_records_with(&items, &left_out)?;
        Ok((indexed, items))
    }

    fn read_records_with(
        &mut self,
        items: &Items,
        left_out: &[LeftOut],
    ) -> Result<Indexed, CliError> {
        let indexed = self.bring(items, left_out)?;
        self.note_seen()?;
        Ok(indexed)
    }

    /// Brings the database up to date with the records of `here`, unless the server says that it is.
    fn bring(&mut self, items: &Items, left_out: &[LeftOut]) -> Result<Indexed, CliError> {
        // a database that was lost meanwhile holds nothing, whatever the server remembers of it
        if self.is_current && self.is_indexed()? && !self.misses_a_private_event()? {
            return Ok(Indexed::default());
        }
        index_with(
            &mut self.db,
            &self.here,
            &self.repo,
            self.private.as_deref(),
            items,
            left_out,
        )
        .map_err(index_error)
    }

    /// Whether the database has read the records of `here` once.
    fn is_indexed(&self) -> Result<bool, DbError> {
        Ok(self
            .db
            .conn()
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM repository WHERE name = ?1 AND indexed)",
            )?
            .query_row([&self.here], |row| row.get(0))?)
    }

    /// Whether an event of a private work could not be read. It may come back, and nothing in the records says so then.
    pub(crate) fn misses_a_private_event(&self) -> Result<bool, DbError> {
        if self.private.is_none() {
            return Ok(false);
        }
        Ok(self
            .db
            .conn()
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM work JOIN event ON event.work = work.key WHERE work.private AND json_extract(event.body, '$.event') = 'private')")?
            .query_row([], |row| row.get(0))?)
    }

    /// Notes the sessions that called the server lately.
    fn note_seen(&self) -> Result<(), CliError> {
        for seen in &self.seen {
            hold::seen(
                self.db.conn(),
                &seen.actor,
                &seen.session,
                seen.at.timestamp(),
            )?;
        }
        Ok(())
    }

    /// Whether this repository has no code, so that its works are for others.
    pub(crate) fn is_without_code(&self) -> bool {
        self.covered
            .iter()
            .any(|held| held.without_code && held.name == self.here)
    }

    /// Whether the caller may write in `repository`, and so read its private works.
    pub(crate) fn may_write(&self, repository: &str) -> bool {
        self.covered
            .iter()
            .any(|held| held.writable && held.name == repository)
    }

    /// Whether the caller may read a work of `repository`, `private` or not, and not only its id and state.
    pub(crate) fn shows(&self, repository: &str, private: bool) -> bool {
        self.covered
            .iter()
            .any(|held| held.name == repository && held.shows(private))
    }

    /// The local records checkout path for a readable covered `repository` (0.83).
    pub(crate) fn repo_path(&self, repository: &str) -> Option<&Path> {
        self.covered
            .iter()
            .find(|held| held.readable && held.name.eq_ignore_ascii_case(repository))
            .and_then(|held| held.path.as_deref())
    }

    /// The place on the file itself, what was read of the records of this repository, and whether that changed the file. Of the
    /// items a line settles a directive into, what only the files of this repository say is noted for the others.
    /// `afresh`: nothing the file had of the repository counts any more.
    pub(crate) fn indexed(repo: &Path, afresh: bool) -> Result<(Place, Indexed, bool), CliError> {
        let mut place = Place::open(repo, false)?;
        let before = place.db.conn().total_changes();
        if afresh {
            place
                .db
                .forget(&place.here)
                .map_err(|error| db_error(&error))?;
        }
        let (items, left_out) = Items::read_apart(repo)?;
        let indexed = place.read_records_with(&items, &left_out)?;
        crate::directives::note::bring(&mut place, &items, &left_out)?;
        crate::roadmap::membership::bring(&place, &items)?;
        let changed = place.db.conn().total_changes() > before;
        Ok((place, indexed, changed))
    }
}

/// Who writes: the actor, one word, and the session.
pub(crate) fn writer(author: &AuthorArgs) -> Result<(Caller, SessionId), CliError> {
    let writer =
        crate::workflow::write::writer(author.actor.as_deref(), author.session_id.as_ref())?;
    let caller = Caller {
        actor: writer.actor,
        session: writer.session.to_string(),
    };
    Ok((caller, writer.session))
}

/// Who reads, when the environment names an actor and a session.
pub(crate) fn reader() -> Option<Caller> {
    let actor = std::env::var("CANON_ACTOR").ok()?.trim().to_string();
    let session = crate::authors::session_of_environment()?;
    (!actor.is_empty()).then_some(Caller { actor, session })
}
