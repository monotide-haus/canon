//! Why the server and the host do not agree, and what the server knows of the host for each repository.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use chrono::{DateTime, Utc};
use serde_json::json;

use super::turn::Line;
use super::{log, Host};
#[cfg(doc)]
use super::{PINS_BRANCH, TAGS};
use crate::code::Failed;
use crate::run::{Repository, StoreError};
#[cfg(doc)]
use crate::store::Store;

/// Why the server and the host do not agree.
#[derive(Debug)]
pub(crate) enum Trouble {
    /// The host gave no useful answer.
    Silent(String),
    /// The host holds something the server does not take.
    Odd(String),
    /// The server's own folder.
    Own(StoreError),
}

impl From<StoreError> for Trouble {
    fn from(failure: StoreError) -> Trouble {
        Trouble::Own(failure)
    }
}

impl From<crate::git::GitError> for Trouble {
    fn from(failure: crate::git::GitError) -> Trouble {
        Trouble::Own(failure.into())
    }
}

impl From<Failed> for Trouble {
    fn from(failed: Failed) -> Trouble {
        Trouble::Silent(match failed {
            Failed::Absent(_) => "it does not have what was asked for".to_string(),
            Failed::Unreachable(why) => why,
        })
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::Silent(why) => write!(f, "the git host gave no answer: {why}"),
            Trouble::Odd(why) => write!(f, "the git host's records are not taken: {why}"),
            Trouble::Own(failure) => failure.fmt(f),
        }
    }
}

/// What the server knows of the host for one repository.
#[derive(Debug, Clone, Default)]
pub(crate) struct Contact {
    /// Whether the folder is on the host's state, as far as the last contact said.
    pub(crate) agreed: bool,
    /// Whether the host said that it has no records of a repository the server does not have either.
    pub(crate) absent: bool,
    /// Whether a first push or a fill runs, which may take long.
    pub(crate) busy: bool,
    pub(crate) trouble: Option<Since>,
    /// Whether the host lost the branch it had.
    pub(crate) gone: bool,
    /// When a writer last gave up because another process had the host.
    pub(crate) occupied: Option<Instant>,
    /// The [`TAGS`] the host has, each as `<local name> <object>`.
    pub(crate) tags: BTreeSet<String>,
    /// The commits [`PINS_BRANCH`] holds; `None` until the host was asked.
    pub(crate) held: Option<Arc<BTreeSet<String>>>,
    /// When the log last named what nobody has confirmed.
    pub(crate) told: Option<Instant>,
}

#[derive(Debug, Clone)]
pub(crate) struct Since {
    pub(crate) began: DateTime<Utc>,
    /// When it was last met.
    pub(crate) met: Instant,
    /// What a reader is told, without the time.
    pub(crate) what: &'static str,
    pub(crate) why: String,
}

/// The state of a [`Store`] whose records live on a host.
#[derive(Debug, Default)]
pub(crate) struct Hosting {
    pub(crate) host: Option<Host>,
    lines: Mutex<HashMap<Repository, Arc<Line>>>,
    contacts: Mutex<HashMap<Repository, Contact>>,
}

impl Hosting {
    pub(crate) fn line(&self, repository: &Repository) -> Arc<Line> {
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(lines.entry(repository.clone()).or_default())
    }

    pub(crate) fn contact<T>(
        &self,
        repository: &Repository,
        change: impl FnOnce(&mut Contact) -> T,
    ) -> T {
        let mut contacts = self.contacts.lock().unwrap_or_else(PoisonError::into_inner);
        change(contacts.entry(repository.clone()).or_default())
    }

    /// Why the server does not have `repository` yet, when it is about to have it. `None` when it is not: the settings do not
    /// name it, or the host said that it has no records of it.
    pub(crate) fn awaited(&self, repository: &Repository) -> Option<StoreError> {
        self.host
            .as_ref()
            .filter(|host| host.named.contains(repository))?;
        self.contact(repository, |contact| {
            if contact.absent {
                None
            } else if contact.trouble.is_some() && !contact.busy {
                Some(StoreError::FetchFailed)
            } else {
                Some(StoreError::Awaited)
            }
        })
    }

    pub(crate) fn learned(&self, repository: &Repository, outcome: &Result<(), Trouble>) {
        let changed = self.contact(repository, |contact| {
            contact.agreed = outcome.is_ok();
            let had = contact.trouble.take();
            let Err(trouble) = outcome else {
                return had.is_some().then_some(None);
            };
            let what = match trouble {
                Trouble::Silent(_) => "the git host has not answered",
                Trouble::Odd(_) => "the git host holds records that the server does not take",
                Trouble::Own(_) => "the server cannot compare its records with the git host",
            };
            let new = had.as_ref().is_none_or(|had| had.what != what);
            contact.trouble = Some(Since {
                began: had
                    .filter(|had| had.what == what)
                    .map_or_else(Utc::now, |had| had.began),
                met: Instant::now(),
                what,
                why: trouble.to_string(),
            });
            new.then(|| Some(trouble.to_string()))
        });
        if let Some(error) = changed {
            log(
                "records-host",
                repository,
                &json!({"ok": error.is_none(), "error": error}),
            );
        }
    }
}
