//! The server's folder brought to agree with the host: what lies aside, what is taken and what is sent.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use serde_json::json;

use super::refs::{
    chain, forget, held_by, host_tips, is_in, not_known, now, object, push, refs, refusal, tag,
    vet, Move, Pins, Pushed, Tips,
};
use super::tend::{files_of, hosted};
use super::trouble::Trouble;
use super::{
    log, Host, ASIDE, BRANCH, CODE, CONFIRMED, FETCH, HOSTED, OPERATION, PINS, PINS_BRANCH, PUSH,
    REPLACED, TAKEN,
};
use crate::code::{ask, Remote, FIRST_FETCH};
use crate::git::Git;
use crate::lfs;
use crate::run::{Repository, StoreError, Writer, RECORDS_REF};
use crate::store::{at, commit_object, history, records_tip, revision, unavailable, Note, Store};

impl Store {
    /// Before a write: the folder is on the host's state and nothing lies aside, or the write is refused. `call` is its key.
    pub(crate) fn ready(
        &self,
        host: &Host,
        repository: &Repository,
        asked: Instant,
        call: &str,
    ) -> Result<(), StoreError> {
        let folder = self.folder(repository).map_err(not_known)?;
        let aside = object(&folder, ASIDE).map_err(not_known)?;
        let contact = self.hosting.contact(repository, |contact| contact.clone());
        if contact.agreed && aside.is_none() {
            return Ok(());
        }
        // writers that waited while the host was asked share the answer
        let why = match contact.trouble.filter(|trouble| trouble.met > asked) {
            Some(trouble) => trouble.why,
            None => match self.agree(host, repository) {
                Ok(()) => return Ok(()),
                Err(trouble) => trouble.to_string(),
            },
        };
        Err(refusal(&folder, call, why))
    }

    /// Settle what lies aside and put the folder on the host's state. The caller has the repository's turn.
    pub(crate) fn agree(&self, host: &Host, repository: &Repository) -> Result<(), Trouble> {
        let outcome = self.compare(host, repository);
        self.hosting.learned(repository, &outcome);
        outcome
    }

    fn compare(&self, host: &Host, repository: &Repository) -> Result<(), Trouble> {
        let folder = self.folder(repository)?;
        let remote = host.remote(repository)?;
        if let Some(aside) = object(&folder, ASIDE)? {
            self.settle_aside(repository, &folder, &remote, &aside)?;
            return Ok(());
        }
        let local = records_tip(&folder)?;
        match self.host_state(repository, &folder, &remote)? {
            Some(theirs) if theirs == local => {}
            Some(theirs) => self.take(repository, &folder, &remote, &theirs)?,
            None => self.send_all(repository, &folder, &remote, &local)?,
        }
        hosted(&folder)?;
        Ok(())
    }

    /// The host's branch of a repository the server has: `None` only before the host had its records. A branch that is gone is
    /// neither taken nor filled, because nobody knows what became of the host.
    pub(crate) fn host_state(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
    ) -> Result<Option<String>, Trouble> {
        let Tips {
            records: theirs,
            pins,
        } = host_tips(folder, remote)?;
        self.know_pins(repository, folder, remote, pins)?;
        let gone = theirs.is_none() && at("read", folder, folder.join(HOSTED).try_exists())?;
        let was = self.hosting.contact(repository, |contact| {
            std::mem::replace(&mut contact.gone, gone)
        });
        if !gone {
            return Ok(theirs);
        }
        if !was {
            self.tell(repository, folder, true)?;
        }
        Err(Trouble::Odd(
            "its branch is gone, and the server had its records there; `canon-server publish` puts them there again".to_string(),
        ))
    }

    /// Take over which commits the host holds: `theirs` is the end of its chain.
    pub(crate) fn know_pins(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        theirs: Option<String>,
    ) -> Result<(), Trouble> {
        let known = self
            .hosting
            .contact(repository, |contact| contact.held.is_some());
        let here = object(folder, PINS)?;
        if known && here == theirs {
            return Ok(());
        }
        let held = match theirs {
            None => {
                forget(folder, PINS)?;
                BTreeSet::new()
            }
            Some(theirs) => {
                if here.as_ref() != Some(&theirs) {
                    if object(folder, &format!("{theirs}^{{commit}}"))?.is_some() {
                        history(folder, &["update-ref", PINS, &theirs]).run()?;
                    } else {
                        let branch = format!("+{PINS_BRANCH}:{PINS}");
                        let args = [
                            "fetch",
                            "-q",
                            "--no-tags",
                            "--no-write-fetch-head",
                            &remote.url,
                            &branch,
                        ];
                        ask(folder, remote, &args, FETCH)?;
                    }
                }
                held_by(folder, PINS)?
            }
        };
        self.hosting
            .contact(repository, |contact| contact.held = Some(Arc::new(held)));
        Ok(())
    }

    /// The code commits of the folder that the host does not hold, `None` when it holds all of them.
    pub(crate) fn new_pins(
        &self,
        repository: &Repository,
        folder: &Path,
    ) -> Result<Option<Pins>, StoreError> {
        let mut held: BTreeSet<String> = refs(folder, &[CODE])?
            .iter()
            .filter_map(|line| line.split_once(' '))
            .map(|(_, commit)| commit.to_string())
            .collect();
        let there = self
            .hosting
            .contact(repository, |contact| contact.held.clone())
            .unwrap_or_default();
        let new: Vec<&String> = held.difference(&there).collect();
        if new.is_empty() {
            return Ok(None);
        }
        let old = object(folder, PINS)?.unwrap_or_default();
        let end = chain(folder, &old, &new)?;
        held.extend(there.iter().cloned());
        Ok(Some(Pins { old, end, held }))
    }

    pub(crate) fn pins_taken(
        &self,
        repository: &Repository,
        folder: &Path,
        pins: Option<Pins>,
    ) -> Result<(), StoreError> {
        let Some(Pins { end, held, .. }) = pins else {
            return Ok(());
        };
        // read anew should the ref not move
        self.hosting
            .contact(repository, |contact| contact.held = None);
        history(folder, &["update-ref", PINS, &end]).run()?;
        self.hosting
            .contact(repository, |contact| contact.held = Some(Arc::new(held)));
        Ok(())
    }

    /// Push the whole history to a host that has nothing of it.
    pub(crate) fn send_all(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        local: &str,
    ) -> Result<(), Trouble> {
        lfs::send(folder, remote, &files_of(folder, local)?, FIRST_FETCH)?;
        let pins = self.new_pins(repository, folder)?;
        let mut moves = vec![Move::records(local, "")];
        moves.extend(pins.as_ref().map(Pins::to_move));
        match push(folder, remote, &moves, FIRST_FETCH) {
            Pushed::Taken => Ok(self.pins_taken(repository, folder, pins)?),
            Pushed::Moved => Err(Trouble::Odd(
                "somebody else pushed records to it at the same time".to_string(),
            )),
            Pushed::Refused(why) | Pushed::Silent(why) => Err(Trouble::Silent(why)),
        }
    }

    /// Find out what became of the push of `aside`: whether the records now hold it. After `false` it cannot arrive any more.
    pub(crate) fn settle_aside(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        aside: &str,
    ) -> Result<bool, Trouble> {
        // each turn of the loop answers a commit that came onto the host while it was asked
        for _ in 0..3 {
            let local = records_tip(folder)?;
            let theirs = self
                .host_state(repository, folder, remote)?
                .ok_or_else(|| Trouble::Odd("it has no records yet".to_string()))?;
            if theirs == aside {
                self.put_on(repository, aside)?;
                forget(folder, ASIDE)?;
                return Ok(true);
            }
            if theirs != local {
                self.take(repository, folder, remote, &theirs)?;
                let held = is_in(folder, aside, RECORDS_REF)?;
                forget(folder, ASIDE)?;
                return Ok(held);
            }
            let tree = Git::new(folder, ["rev-parse", &format!("{local}^{{tree}}")]).text()?;
            let note = Note {
                subject: "a push without an answer is shut out",
                writer: Writer {
                    token: "canon-server",
                    actor: "",
                    session: "",
                    call: "",
                },
                trailers: &[("Canon-Shut-Out", aside)],
            };
            let empty = commit_object(folder, &tree, &local, revision(folder)? + 1, &note)?;
            match push(folder, remote, &[Move::records(&empty, &local)], PUSH) {
                Pushed::Taken => {
                    self.put_on(repository, &empty)?;
                    forget(folder, ASIDE)?;
                    return Ok(false);
                }
                Pushed::Moved => {}
                Pushed::Refused(why) | Pushed::Silent(why) => return Err(Trouble::Silent(why)),
            }
        }
        Err(Trouble::Silent("its branch moves all the time".to_string()))
    }

    /// Put the folder on `theirs`, a state of the host the server did not make, and keep what it does not hold.
    fn take(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        theirs: &str,
    ) -> Result<(), Trouble> {
        let there = format!("{theirs}^{{commit}}");
        let theirs = if object(folder, &there)?.is_some() {
            theirs.to_string()
        } else {
            let branch = format!("+{BRANCH}:{TAKEN}");
            let args = [
                "fetch",
                "-q",
                "--no-tags",
                "--no-write-fetch-head",
                &remote.url,
                &branch,
            ];
            ask(folder, remote, &args, FETCH)?;
            // the branch may have moved again since it was asked
            object(folder, TAKEN)?.unwrap_or_else(|| theirs.to_string())
        };
        let local = records_tip(folder)?;
        vet(folder, &local, &theirs)?;
        Store::bring_files(repository, folder, remote, &theirs, FETCH)?;
        let writes = format!("--grep=^{OPERATION}: ");
        let left: u64 = Git::new(
            folder,
            [
                "rev-list",
                "--count",
                &writes,
                &local,
                &format!("^{theirs}"),
                "--",
            ],
        )
        .text()?
        .parse()
        .map_err(|_unparsed| unavailable("git rev-list gave no number"))?;
        if left > 0 {
            let facts = json!({"writes": left, "at": now(), "by": theirs});
            tag(folder, &format!("{REPLACED}{local}"), &local, &facts)?;
            // the same commit may have been left behind and confirmed before
            forget(folder, &format!("{CONFIRMED}{local}"))?;
        }
        self.put_on(repository, &theirs)?;
        log(
            "records-taken",
            repository,
            &json!({"from": local, "to": theirs, "writes": left}),
        );
        self.tell(repository, folder, true)?;
        Ok(())
    }

    /// Put the folder on the commit `to`, which the host holds and no write that ends now made.
    pub(crate) fn put_on(&self, repository: &Repository, to: &str) -> Result<(), StoreError> {
        self.exclusive(repository, |folder| {
            self.ours.takes(repository, to);
            crate::store::put_on(folder, to)
        })
    }
}
