//! A write to a store whose records live on a host, up to the push of the writes that share it.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;

use super::refs::{forget, not_known, object, push, refusal, Move, Pins, Pushed};
use super::trouble::Trouble;
use super::turn::{End, Turn};
use super::{log, Host, ASIDE, ASK, CALL, FILES, OPERATION, PUSH};
use crate::code::Remote;
use crate::git::Git;
use crate::lfs;
use crate::run::{receipt, Folder, Placed, Repository, StoreError, Writer, RECORDS_REF};
use crate::store::{history, put_on, records_tip, revision, set_aside, unavailable, Note, Store};

// ── a store whose records live on a host ──

/// A write that ran in the folder.
pub(crate) struct Job<'a> {
    pub commit: &'a str,
    pub writer: &'a Writer<'a>,
    pub operation: &'a str,
    pub files: &'a [Placed],
}

impl Store {
    /// The same store with the records of the repositories `host` names on it.
    #[must_use]
    pub fn on_host(mut self, host: Option<Host>) -> Store {
        self.hosting.host = host;
        self
    }

    pub(crate) fn host_of(&self, repository: &Repository) -> Option<&Host> {
        self.hosting
            .host
            .as_ref()
            .filter(|host| host.named.contains(repository))
    }

    /// How many writes about `repository` wait for their turn, the one that has it not counted.
    pub fn waiting(&self, repository: &Repository) -> usize {
        self.hosting.line(repository).queue().waiting
    }

    /// The write `job` of a repository whose records live on `host`: answered when the host has its commit.
    ///
    /// # Errors
    /// [`StoreError::Host`]: nothing was written. [`StoreError::Unconfirmed`]: nobody knows.
    pub(crate) fn write_on_host(
        &self,
        host: &Host,
        repository: &Repository,
        job: &Job<'_>,
        run: &mut dyn FnMut(&Folder<'_>) -> bool,
    ) -> Result<u64, StoreError> {
        let asked = Instant::now();
        let folder = self.folder(repository).map_err(not_known)?;
        // without that answer nobody knows whether this is a repeat of a write that is there
        let mut repeated = || {
            self.repeated(repository, &folder, job, run)
                .map_err(not_known)
        };
        if let Some(revision) = repeated()? {
            return Ok(revision);
        }
        // the turn is held for as long as that takes, and no writer waits for so long
        if self.hosting.contact(repository, |contact| contact.busy) {
            let why = "the records are on their way between the server and the git host";
            let refused = refusal(&folder, job.writer.call, why.to_string());
            // it may have been settled since
            return repeated()?.ok_or(refused);
        }
        let line = self.hosting.line(repository);
        // from here on nothing may end the turn early while others' commits wait for their push
        let turn = line.writer();
        let occupied = self
            .hosting
            .contact(repository, |contact| contact.occupied)
            .is_some_and(|met| met > asked);
        if let Err(kept_out) = turn.across(&folder, if occupied { Duration::ZERO } else { ASK }) {
            // those who waited beside this one do not wait as long again
            self.hosting.contact(repository, |contact| {
                contact.occupied = Some(Instant::now());
            });
            let refused = refusal(&folder, job.writer.call, kept_out.to_string());
            return repeated()?.ok_or(refused);
        }
        if turn.is_first() {
            if let Err(refused) = self.ready(host, repository, asked, job.writer.call) {
                // it may have been settled while this one waited
                return repeated()?.ok_or(refused);
            }
        }
        let call = [
            (OPERATION, job.operation),
            ("Canon-Code", job.commit),
            (CALL, job.writer.call),
        ];
        let note = Note {
            subject: job.operation,
            writer: *job.writer,
            trailers: &call,
        };
        let ran = self
            .exclusive(repository, |folder| {
                set_aside(repository, folder, job, &note, run)
            })
            .map_err(|failure| match failure {
                // the first attempt of the same call may lie aside and still reach the host
                StoreError::Unavailable(why) => refusal(&folder, job.writer.call, why),
                other => other,
            });
        let ran = match ran {
            Ok((_, true)) => Store::files_first(host, repository, &folder, &turn).and(ran),
            ran => ran,
        };
        let revision = ran.as_ref().ok().map(|(revision, _)| *revision);
        let Some(end) = turn.join(matches!(ran, Ok((_, true)))) else {
            return ran.map(|(revision, _)| revision);
        };
        if turn.is_last(host.gather) {
            turn.close(match self.deliver(host, repository) {
                Ok(()) => End::Done,
                Err(StoreError::Unconfirmed(why)) => End::Unknown(why),
                Err(StoreError::Host(why)) => End::Nothing(why),
                // the commits may still lie aside
                Err(other) => End::Unknown(other.to_string()),
            });
        }
        drop(turn);
        let Some(revision) = revision else {
            return ran.map(|(revision, _)| revision);
        };
        // an answer that was judged on top of the others' commits is true only when the host has them
        drop(line.wait(line.queue(), |_| end.get().is_none()));
        match end.get() {
            Some(End::Done) => Ok(revision),
            Some(End::Nothing(why)) => Err(StoreError::Host(why.clone())),
            Some(End::Unknown(why)) => Err(StoreError::Unconfirmed(why.clone())),
            None => Err(StoreError::Unconfirmed("the push has no end".to_string())),
        }
    }

    /// Put the files of the last commit aside on the host. When they do not arrive, that commit is taken out and the ones
    /// before it stay.
    ///
    /// # Errors
    /// [`StoreError::Host`] and [`StoreError::Invalid`]: nothing of the write is kept.
    fn files_first(
        host: &Host,
        repository: &Repository,
        folder: &Path,
        turn: &Turn<'_>,
    ) -> Result<(), StoreError> {
        let send = || -> Result<(), StoreError> {
            let files = lfs::of_commits(folder, &["-1", ASIDE])?;
            if files.is_empty() {
                return Ok(());
            }
            if files.iter().any(|file| !file.is_held(folder)) {
                return Err(StoreError::Invalid {
                    what: "a git LFS pointer in place of the file it stands for".to_string(),
                    problem: "`git lfs pull` fetches the file".to_string(),
                });
            }
            let remote = host.remote(repository).map_err(unavailable)?;
            lfs::send(folder, &remote, &files, FILES)
                .map_err(|failed| unavailable(Trouble::from(failed)))
        };
        let Err(why) = send() else {
            return Ok(());
        };
        let taken_out = (|| {
            let before =
                Git::new(folder, ["rev-parse", "--verify", &format!("{ASIDE}^")]).text()?;
            if before == records_tip(folder)? {
                return forget(folder, ASIDE);
            }
            history(folder, &["update-ref", ASIDE, &before]).run()?;
            Ok(())
        })();
        if let Err(failure) = taken_out {
            // it must not go out with the others: the next write settles what lies aside first
            let why = format!("{why}, and its commit cannot be taken out: {failure}");
            turn.close(End::Unknown(why.clone()));
            return Err(StoreError::Unconfirmed(why));
        }
        Err(match why {
            StoreError::Unavailable(why) => StoreError::Host(why),
            other => other,
        })
    }

    /// Fetch the files the tree `treeish` names from the host: the paths of those it does not have, which the log names too.
    pub(crate) fn bring_files(
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        treeish: &str,
        limit: Duration,
    ) -> Result<Vec<String>, Trouble> {
        let missing = lfs::bring(folder, remote, treeish, limit)?;
        if !missing.is_empty() {
            log("files-missing", repository, &json!({"files": missing}));
        }
        Ok(missing)
    }

    /// The answer of a call the host has confirmed before: it lies in the records, so nobody has to be asked. `None` for any
    /// other call.
    fn repeated(
        &self,
        repository: &Repository,
        folder: &Path,
        job: &Job<'_>,
        run: &mut dyn FnMut(&Folder<'_>) -> bool,
    ) -> Result<Option<u64>, StoreError> {
        if job.writer.call.is_empty() {
            return Ok(None);
        }
        // asked without the lock, which a running write holds: the caller is to stand in the line by then
        let receipt = receipt(job.writer.call);
        let name = format!("{RECORDS_REF}:{receipt}");
        if Git::new(folder, ["cat-file", "-e", &name])
            .answer()?
            .is_none()
        {
            return Ok(None);
        }
        self.shared(repository, |folder| {
            // the host may have been put back since
            if !folder.join(&receipt).is_file() {
                return Ok(None);
            }
            // it finds the answer; for a write about works canon gives it again and records nothing
            run(&Folder {
                path: folder,
                commit: job.commit,
                history: RECORDS_REF,
            });
            revision(folder).map(Some)
        })
    }

    /// Push the commits that lie aside and put the folder on the last of them.
    ///
    /// # Errors
    /// [`StoreError::Host`] is proven: nothing was sent, or the host was asked after the push and does not have them. After any
    /// other nobody knows whether the host has them or will.
    fn deliver(&self, host: &Host, repository: &Repository) -> Result<(), StoreError> {
        let folder = self.folder(repository)?;
        let made = &object(&folder, ASIDE)?
            .ok_or_else(|| unavailable("the commits of the writes are gone"))?;
        let parent = records_tip(&folder)?;
        // the host is asked first: git's words about a push that failed do not prove that nothing was sent
        let asked = (|| -> Result<_, Trouble> {
            let remote = host.remote(repository)?;
            let theirs = self.host_state(repository, &folder, &remote)?;
            let pins = self.new_pins(repository, &folder)?;
            Ok((remote, theirs, pins))
        })();
        let (remote, theirs, pins) = match asked {
            Ok(asked) => asked,
            Err(trouble) => {
                forget(&folder, ASIDE)?;
                let why = trouble.to_string();
                self.hosting.learned(repository, &Err(trouble));
                return Err(StoreError::Host(why));
            }
        };
        if theirs.as_ref() != Some(&parent) {
            forget(&folder, ASIDE)?;
            // for the next write and for reads; what keeps them apart is logged
            drop(self.agree(host, repository));
            return Err(StoreError::Host(
                "the records changed on the git host".to_string(),
            ));
        }
        let mut moves = vec![Move::records(made, &parent)];
        moves.extend(pins.as_ref().map(Pins::to_move));
        let (why, said_no) = match push(&folder, &remote, &moves, PUSH) {
            Pushed::Taken => {
                // whatever fails here, the host has it, and the next request settles it first
                return self
                    .pins_taken(repository, &folder, pins)
                    .and_then(|()| {
                        self.exclusive(repository, |folder| {
                            self.ours.writes(repository, &records_tip(folder)?, made);
                            put_on(folder, made)
                        })
                    })
                    .and_then(|()| forget(&folder, ASIDE))
                    .map_err(|failure| {
                        self.hosting
                            .contact(repository, |contact| contact.agreed = false);
                        StoreError::Unconfirmed(failure.to_string())
                    });
            }
            Pushed::Refused(why) => (why, true),
            Pushed::Moved => ("the records changed on the git host".to_string(), false),
            Pushed::Silent(why) => (why, false),
        };
        // after a refusal of the host's own nothing is on its way, so there is nothing to shut out
        let unchanged = said_no
            && matches!(self.host_state(repository, &folder, &remote), Ok(Some(tip)) if tip == parent);
        let settled = if unchanged {
            forget(&folder, ASIDE)?;
            Ok(false)
        } else {
            self.settle_aside(repository, &folder, &remote, made)
        };
        let known = settled.as_ref().map(|_| ()).map_err(|trouble| {
            Trouble::Silent(format!(
                "{trouble}, after a push that is not settled: {why}"
            ))
        });
        self.hosting.learned(repository, &known);
        match settled {
            Ok(true) => Ok(()),
            Ok(false) => Err(StoreError::Host(why)),
            Err(trouble) => Err(StoreError::Unconfirmed(trouble.to_string())),
        }
    }
}
