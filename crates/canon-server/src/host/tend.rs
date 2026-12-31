//! What the server does on its own for a hosted repository, and what a reader is told of it.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use serde_json::json;

use super::refs::{Pushed, Tips, held_by, host_tips, outdated, push, refs, unconfirmed, whole};
use super::trouble::Trouble;
use super::{
    ASK, BRANCH, CODE, HOSTED, Host, LOOK, PINS, PINS_BRANCH, REPEAT, REPLACED, TAGS, log,
};
use crate::code::{Code, FIRST_FETCH, ask};
use crate::git::Git;
use crate::import::unchanged;
use crate::run::{RECORDS_REF, Repository, StoreError, log_problem};
use crate::store::{
    Store, at, entries, history, init, is_closed, records_tip, revision, set_closed, settle,
    unavailable, unlock,
};
use crate::{code, lfs};

impl Store {
    /// Name in the log that the host's branch is gone, and each move of the host that left writes behind and that nobody has
    /// confirmed.
    pub(crate) fn tell(
        &self,
        repository: &Repository,
        folder: &Path,
        at_once: bool,
    ) -> Result<(), StoreError> {
        let (due, gone) = self.hosting.contact(repository, |contact| {
            let due = at_once || contact.told.is_none_or(|told| told.elapsed() >= REPEAT);
            if due {
                contact.told = Some(Instant::now());
            }
            (due, contact.gone)
        });
        if due && gone {
            log("records-gone", repository, &json!({}));
        }
        if due {
            for (kept, facts) in unconfirmed(folder)? {
                log(
                    "records-replaced",
                    repository,
                    &json!({"writes": facts["writes"], "kept": kept}),
                );
            }
        }
        Ok(())
    }

    /// What everybody who works in `repository` has to know of its records.
    pub(crate) fn notice(&self, repository: &Repository) -> Option<String> {
        self.host_of(repository)?;
        let folder = self.folder(repository).ok()?;
        let contact = self.hosting.contact(repository, |contact| contact.clone());
        let mut lines = Vec::new();
        if contact.gone {
            lines.push("the git host has lost its branch of these records: no write is taken until the server's operator puts it there again or names another host".to_string());
        } else if let Some(trouble) = &contact.trouble {
            lines.push(format!(
                "{} since {} UTC; these are the records it last confirmed",
                trouble.what,
                trouble.began.format("%Y-%m-%d %H:%M")
            ));
        } else if !contact.agreed && !folder.join(HOSTED).exists() {
            lines.push("the git host does not have these records yet".to_string());
        }
        match unconfirmed(&folder) {
            Ok(left) => lines.extend(left.into_iter().map(|(kept, facts)| {
                let writes = facts["writes"].as_u64().unwrap_or_default();
                let one = writes == 1;
                let at = facts["at"].as_str().unwrap_or_default();
                format!(
                    "{writes} {} answered as done {} not in the current records: the git host was put back at {} UTC. The server keeps {} as {}; `canon records missing` lists {}, and the server's operator ends this",
                    if one { "write" } else { "writes" },
                    if one { "is" } else { "are" },
                    at.get(..16).unwrap_or(at).replace('T', " "),
                    if one { "it" } else { "them" },
                    kept.get(..8).unwrap_or(&kept),
                    if one { "it" } else { "them" },
                )
            })),
            Err(failure) => {
                log_problem("the kept writes cannot be read", &failure);
                lines.push("the server cannot say whether the git host was put back".to_string());
            }
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// Whether the host has records of `repository`, which is made in `folder`.
    ///
    /// # Errors
    /// [`StoreError::Invalid`] when it has; [`StoreError::Unavailable`] when it does not say.
    pub(crate) fn not_on_host_yet(
        &self,
        repository: &Repository,
        folder: &Path,
    ) -> Result<(), StoreError> {
        let Some(host) = self.host_of(repository) else {
            return Ok(());
        };
        let remote = host.remote(repository).map_err(unavailable)?;
        no_records(&host_tips(folder, &remote).map_err(unavailable)?)
    }

    /// Before a new repository gets its place: send the records in `folder` to the host, when they are to live there.
    ///
    /// # Errors
    /// [`StoreError::Invalid`] when the host has records of it; [`StoreError::Unavailable`] when it did not take them.
    pub(crate) fn publish_new(
        &self,
        repository: &Repository,
        folder: &Path,
    ) -> Result<(), StoreError> {
        let Some(host) = self.host_of(repository) else {
            return Ok(());
        };
        let remote = host.remote(repository).map_err(unavailable)?;
        let tips = host_tips(folder, &remote).map_err(unavailable)?;
        no_records(&tips)?;
        // before the records are there for another process to fetch
        let making = self.making(repository);
        let note = if is_closed(folder)? { "closed" } else { "" };
        at("write", &making, fs::write(&making, note))?;
        self.know_pins(repository, folder, &remote, tips.pins)
            .map_err(unavailable)?;
        let local = records_tip(folder)?;
        self.send_all(repository, folder, &remote, &local)
            .map_err(unavailable)?;
        hosted(folder)
    }

    /// Look at the host once: fetch a repository the server does not have, else agree with the host.
    ///
    /// # Errors
    /// What kept the two apart; reads go on.
    pub fn tend(&self, code: &Code, repository: &Repository) -> Result<(), StoreError> {
        let Some(host) = self.host_of(repository) else {
            return Ok(());
        };
        let here = self.has(repository)?;
        let long = !here || {
            let path = self.folder(repository)?.join(HOSTED);
            !at("read", &path, path.try_exists())?
        };
        // before the turn, so that no writer begins to wait for it
        self.hosting
            .contact(repository, |contact| contact.busy = long);
        let line = self.hosting.line(repository);
        let turn = line.alone();
        if here {
            let kept_out = turn.across(&self.folder(repository)?, ASK);
            if kept_out.is_err() {
                self.hosting
                    .contact(repository, |contact| contact.busy = false);
                return kept_out;
            }
            unlock(repository, &self.folder(repository)?);
        }
        let outcome = if here {
            self.agree(host, repository)
        } else {
            let filled = self.fill(host, code, repository);
            self.hosting.learned(repository, &filled);
            filled
        };
        self.hosting
            .contact(repository, |contact| contact.busy = false);
        let said = outcome.map_err(|trouble| match trouble {
            Trouble::Own(failure) => failure,
            other => StoreError::Host(other.to_string()),
        });
        if self.has(repository)? {
            let folder = self.folder(repository)?;
            if said.is_ok() {
                self.send_beside(host, repository, &folder)?;
            }
            self.tell(repository, &folder, false)?;
        }
        said
    }

    /// Send what no write brought to the host yet: commits a read named, what a move of the host left behind, a confirmation.
    fn send_beside(
        &self,
        host: &Host,
        repository: &Repository,
        folder: &Path,
    ) -> Result<(), StoreError> {
        let pins = self.new_pins(repository, folder)?;
        let tags = refs(folder, &TAGS.map(|(here, _)| here))?;
        let sent = self
            .hosting
            .contact(repository, |contact| contact.tags.clone());
        // the server alone makes these tags, so its state of one replaces the host's
        let new: Vec<String> = tags
            .difference(&sent)
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(name, _)| {
                let (here, there) = TAGS.iter().find(|(here, _)| name.starts_with(here))?;
                Some(format!("+{name}:{}", name.replacen(here, there, 1)))
            })
            .collect();
        if pins.is_none() && new.is_empty() {
            return Ok(());
        }
        let remote = host.remote(repository).map_err(unavailable)?;
        if let Some(pins) = pins {
            match push(folder, &remote, &[pins.to_move()], FIRST_FETCH) {
                Pushed::Taken => self.pins_taken(repository, folder, Some(pins))?,
                // the next look finds out what the host holds
                Pushed::Moved => return Ok(()),
                Pushed::Refused(why) | Pushed::Silent(why) => {
                    return Err(unavailable(Trouble::Silent(why)));
                }
            }
        }
        if !new.is_empty() {
            // the commits a move of the host left behind hold files too
            for kept in new
                .iter()
                .filter_map(|name| name.strip_prefix('+')?.strip_prefix(REPLACED))
                .filter_map(|name| name.split(':').next())
            {
                let files = lfs::of_commits(folder, &[kept, &format!("^{RECORDS_REF}")])?;
                lfs::send(folder, &remote, &files, FIRST_FETCH)
                    .map_err(|failed| unavailable(Trouble::from(failed)))?;
            }
            let mut args = vec!["push", "-q", &remote.url];
            args.extend(new.iter().map(String::as_str));
            ask(folder, &remote, &args, FIRST_FETCH)
                .map_err(|failed| unavailable(Trouble::from(failed)))?;
            self.hosting
                .contact(repository, |contact| contact.tags = tags);
        }
        Ok(())
    }

    /// Make the folder of a repository from the host's records and the code host's branches.
    fn fill(&self, host: &Host, code: &Code, repository: &Repository) -> Result<(), Trouble> {
        let remote = host.remote(repository)?;
        let source = code.source(repository).ok_or_else(|| {
            Trouble::Odd(format!(
                "{} is not an owner this server serves",
                repository.owner()
            ))
        })?;
        let mut absent = false;
        let mut trouble = None;
        let made = self.create(repository, |folder| {
            init(folder, &code::address(source, repository))?;
            let filled = (|| -> Result<(), Trouble> {
                let tips = host_tips(folder, &remote)?;
                if tips.records.is_none() {
                    absent = true;
                    return Ok(());
                }
                // the host has the records: what asks while they are fetched is told so
                self.hosting
                    .contact(repository, |contact| contact.absent = false);
                let mut args = vec![
                    "fetch".to_string(),
                    "-q".to_string(),
                    "--no-tags".to_string(),
                    "--no-write-fetch-head".to_string(),
                    remote.url.clone(),
                    format!("+{BRANCH}:{RECORDS_REF}"),
                ];
                if tips.pins.is_some() {
                    args.push(format!("+{PINS_BRANCH}:{PINS}"));
                }
                args.extend(
                    TAGS.iter()
                        .map(|(here, there)| format!("+{there}*:{here}*")),
                );
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                ask(folder, &remote, &args, FIRST_FETCH)?;
                whole(folder, RECORDS_REF)?;
                revision(folder)?;
                outdated(folder)?;
                Store::bring_files(repository, folder, &remote, RECORDS_REF, FIRST_FETCH)?;
                if tips.pins.is_some() {
                    let pins: String = held_by(folder, PINS)?
                        .iter()
                        .map(|sha| format!("update {CODE}{sha} {sha}\n"))
                        .collect();
                    // git flushes each ref on its own, about a minute for three thousand, so these are not flushed here
                    Git::new(folder, ["update-ref", "--stdin"])
                        .stdin(pins)
                        .run()?;
                }
                // all refs in one file, flushed once, before the folder gets its place: cut off earlier, the fill starts anew
                history(folder, &["pack-refs", "--all"]).run()?;
                Ok(())
            })();
            if let Err(why) = filled {
                trouble = Some(why);
            }
            if absent || trouble.is_some() {
                // nothing gets its place
                return Err(unavailable("the git host has no records to fetch"));
            }
            // without the code host the records are there all the same; its branches come with the next refresh
            if let Err(why) = code.fetch_into(repository, folder) {
                log("refresh", repository, &json!({"error": why.to_string()}));
            }
            // a closed repository that was cut off in its making stays closed
            let making = self.making(repository);
            if at("read", &making, fs::metadata(&making))?.len() > 0 {
                set_closed(folder, true)?;
            }
            settle(folder)?;
            unchanged(folder, folder, &entries(folder, RECORDS_REF, &[])?)?;
            hosted(folder)
        });
        self.hosting
            .contact(repository, |contact| contact.absent = absent);
        if let Some(why) = trouble {
            return Err(why);
        }
        match made {
            Ok(()) => {
                log("records-fetched", repository, &json!({}));
                Ok(())
            }
            // an import that runs beside was faster
            Err(StoreError::Exists) => Ok(()),
            Err(_) if absent => Ok(()),
            Err(failure) => Err(failure.into()),
        }
    }
}

pub(crate) fn hosted(folder: &Path) -> Result<(), StoreError> {
    let path = folder.join(HOSTED);
    if at("read", &path, path.try_exists())? {
        return Ok(());
    }
    at("write", &path, fs::write(&path, ""))
}

/// Refuse when the host has records.
fn no_records(tips: &Tips) -> Result<(), StoreError> {
    if tips.records.is_none() {
        return Ok(());
    }
    Err(StoreError::Invalid {
        what: "repository".to_string(),
        problem: "has records on the git host already; the server fetches them by itself"
            .to_string(),
    })
}

/// [`Store::tend`] each named repository now and every minute, each on a thread of its own, for the serving process.
pub fn keep(store: &Arc<Store>, code: &Arc<Code>) {
    let Some(host) = &store.hosting.host else {
        return;
    };
    for repository in store.repositories().unwrap_or_default() {
        if !host.named.contains(&repository) {
            log("records-here-only", &repository, &json!({}));
        }
    }
    for repository in host.named() {
        let (store, code) = (Arc::clone(store), Arc::clone(code));
        let repository = repository.clone();
        std::thread::spawn(move || {
            let mut last = None;
            loop {
                let said = store
                    .tend(&code, &repository)
                    .err()
                    .map(|why| why.to_string());
                if said.is_some() && said != last {
                    log("records-host", &repository, &json!({"error": said}));
                }
                last = said;
                std::thread::sleep(LOOK);
            }
        });
    }
}

/// The files the tree `treeish` names.
pub(crate) fn files_of(folder: &Path, treeish: &str) -> Result<Vec<lfs::Pointer>, StoreError> {
    let files = lfs::of_tree(folder, treeish)?;
    Ok(files.into_iter().map(|(_, file)| file).collect())
}
