//! Where the records live: one git folder per repository, `<data>/repos/<owner>/<name>/`.
//!
//! - The folder holds the server's `canon.yaml`, `.canon/`, `canon.project.yaml` when the repository has one (and the spec,
//!   workflow or vocabulary folders they name outside `.canon/`). `.git` holds the
//!   product's commits. No product file is checked out, so **everything in the folder is a record** unless [`LEFT_OUT`]
//!   names it.
//! - The records' own history is [`RECORDS_REF`], one commit per write, on top of the product commit the records came with.
//!   It has an index of its own ([`INDEX`]); the folder's `HEAD` and index are never used for it.
//! - Writes run alone, reads share ([`Store::exclusive`], [`Store::shared`]): in the process by [`Turns`], in which neither
//!   side is passed over while the other one goes on, between processes (`canon-server backup` beside `serve`) by an OS lock on
//!   [`LOCK`].
//! - A write leaves [`MARK`] while it runs. A folder that has the mark when the lock is taken, or when the server starts, is
//!   put back to the last commit first ([`settle`]), so a write counts from the moment its commit is made and not before.
//!
//! A repository is made in `<data>/new/` and moved into place whole ([`Store::create`]), by one process at a time.
//!
//! Records that live on a git host are written through [`crate::host`]: there the history moves when the host has the commit.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use canon_model::paths;
use canon_model::project::named_vocab_dir;
use parking_lot::{FairMutex, RwLock};
use ring::digest::{SHA256, digest};
use serde_json::json;

use crate::git::{Git, GitError, LOCAL};
use crate::host::{ASIDE, Hosting, Job};
use crate::lfs;
use crate::ours::Ours;
use crate::run::{
    ARCHIVE_DIR, Differs, Ends, Folder, Placed, RECORDS_REF, Records, Repository, StoreError,
    Writer, log_problem,
};

/// What of a folder is not in the history: local process state and databases canon derives or keeps by itself. A rollback
/// leaves them alone. The one list; everything else canon writes is a record.
pub const LEFT_OUT: [&str; 7] = [
    paths::REPO_WRITE_LOCK_FILE,
    paths::SCENARIO_INDEX_LOCK_FILE,
    paths::ARTIFACT_STORE_LOCK_FILE,
    paths::PROGRESS_DB_GITIGNORE,
    paths::INDEX_GITIGNORE,
    paths::AUDIT_GITIGNORE,
    paths::DASHBOARD_SNAPSHOT_GITIGNORE,
];

/// The half-written files of canon's atomic writes, `<name>.tmp.<pid>.<hex>`. Not in the history either, and removed by a
/// rollback.
const HALF_WRITTEN: &str = "**/*.tmp.[0-9]*.[0-9a-f]*";

/// Whether [`LEFT_OUT`] names `path`, relative to the folder.
pub fn is_left_out(path: &str) -> bool {
    LEFT_OUT.iter().any(|left| match left.strip_suffix('*') {
        Some(prefix) => path.starts_with(prefix),
        None if left.ends_with('/') => path.starts_with(left),
        None => path == *left,
    })
}

/// The folders of [`paths::CANON_DIR`] beside the ledger that hold nothing the items or the works are read from.
const NOT_OF_WORKS: [&str; 4] = [
    ARCHIVE_DIR,
    ".canon/artifacts",
    paths::INDEX_DIR,
    paths::MIGRATE_DIR,
];

/// The kinds of records that decide which milestone counts a work: where an item went, which scenarios still stand, and milestone schedule events.
const OF_MILESTONES: [&str; 3] = [
    "kind=item_event",
    "kind=scenario_state",
    "kind=milestone_event",
];

/// The kinds of records no state of an item rests on.
const NOT_OF_ITEMS: [&str; 6] = [
    "kind=preservation_event",
    "kind=run",
    "kind=strategy_item",
    "kind=task",
    "kind=trajectory",
    "kind=workflow_event",
];

/// Notes in `differs` that the record or the setting at `path` is another one. What decides is the same as in
/// [`Records::works_key`].
fn note_file(differs: &mut Differs, path: &str) {
    let below = |folder: &str| path.strip_prefix(folder)?.strip_prefix('/');
    let kind = below(paths::LEDGER_DIR).and_then(|rest| rest.split_once('/'));
    match kind {
        Some(("kind=work_event", event)) => {
            let folder = event.split_once('/').map_or("", |(folder, _)| folder);
            differs.works.insert(folder.to_string());
        }
        Some((kind, _)) if NOT_OF_ITEMS.contains(&kind) => {}
        Some((kind, _)) if OF_MILESTONES.contains(&kind) || kind == "kind=directive_event" => {
            differs.grounds = true;
        }
        Some(_) => differs.evidence = true,
        None if NOT_OF_WORKS.iter().any(|folder| below(folder).is_some()) => {}
        None => differs.grounds = true,
    }
}

/// Whether one of the lines about directives in the folder `lines` of the last commit settles one into an item: what canon then
/// notes of the item rests on its evidence, reviews and changes. The names say it.
fn has_settled(folder: &Path, lines: &str) -> Result<bool, StoreError> {
    let below = format!("{lines}/");
    let args = ["ls-tree", "--name-only", RECORDS_REF, "--", &below];
    let names = Git::new(folder, args).text()?;
    Ok(names.lines().any(|name| name.contains("_settled_")))
}

/// The index of the history, kept so that a commit reads only the files that changed.
const INDEX: &str = ".git/canon-records.index";
/// There while a write runs.
const MARK: &str = ".git/canon-writing";
/// The file the OS lock is on.
const LOCK: &str = ".git/canon-store.lock";

/// There while the records of a repository are brought in ([`crate::moving`]). No bundle holds it: a backup notes it.
const CLOSED: &str = ".git/canon-closed";

/// How long a rollback waits for a canon process that outlived the server that started it: the longest a run may take.
const ORPHAN: Duration = Duration::from_secs(65);

/// The key of the commit message that counts the writes.
pub(crate) const REVISION: &str = "Canon-Revision";
/// The bytes of a line of evidence. Measured: 796 on average in 68,000 lines.
const EVIDENCE_LINE: u64 = 800;

pub(crate) fn unavailable(what: impl std::fmt::Display) -> StoreError {
    StoreError::Unavailable(what.to_string())
}

impl From<GitError> for StoreError {
    fn from(failure: GitError) -> StoreError {
        unavailable(failure)
    }
}

/// `result`, with what was being done to `path` in the failure.
pub(crate) fn at<T>(doing: &str, path: &Path, result: io::Result<T>) -> Result<T, StoreError> {
    result.map_err(|cause| unavailable(format!("cannot {doing} {}: {cause}", path.display())))
}

/// Who may be in a folder. Writes queue for `writes` first and only the foremost asks for `folder`, which serves in the order of
/// arrival. So a read waits for the write that runs and at most one more, however many stand behind it, and between two
/// writes the reads that came meanwhile have their turn.
#[derive(Debug, Default)]
struct Turns {
    writes: FairMutex<()>,
    folder: RwLock<()>,
}

/// The records of every repository of one server.
#[derive(Debug)]
pub struct Store {
    data: PathBuf,
    locks: Mutex<HashMap<Repository, Arc<Turns>>>,
    made: AtomicU64,
    pub(crate) ours: Ours,
    pub(crate) hosting: Hosting,
}

impl Store {
    /// The store in `data`, made when it is not there. Every write that was cut off is rolled back.
    ///
    /// # Errors
    /// When `data` cannot be made or listed. A repository that cannot be rolled back is logged and refuses its requests.
    pub fn open(data: &Path) -> Result<Store, StoreError> {
        let store = Store {
            data: at("resolve", data, std::path::absolute(data))?,
            locks: Mutex::default(),
            made: AtomicU64::new(0),
            ours: Ours::default(),
            hosting: Hosting::default(),
        };
        for dir in [store.repos(), store.unfinished()] {
            at("make", &dir, fs::create_dir_all(&dir))?;
        }
        store.sweep_unfinished()?;
        for repository in store.repositories()? {
            let folder = store.path(&repository);
            // one made by an earlier version; one that cannot be set up says so when it needs it
            if let Err(failure) = lfs::set_up(&folder) {
                log_problem("a repository is not set up for git LFS", &failure);
            }
            if !folder.join(MARK).exists() {
                continue;
            }
            let outcome = store.exclusive(&repository, |_| Ok(()));
            eprintln!(
                "{}",
                json!({"event": "rollback", "repository": repository.to_string(), "error": outcome.err().map(|e| e.to_string())})
            );
        }
        Ok(store)
    }

    /// The folder of the server's data.
    pub(crate) fn data(&self) -> &Path {
        &self.data
    }

    fn repos(&self) -> PathBuf {
        self.data.join("repos")
    }

    fn unfinished(&self) -> PathBuf {
        self.data.join("new")
    }

    pub(crate) fn path(&self, repository: &Repository) -> PathBuf {
        self.repos()
            .join(repository.owner())
            .join(repository.name())
    }

    /// The file of one repository's making. [`Store::create`] holds its lock, so that no other process puts the repository in
    /// place meanwhile: the serving one fetches what a making has sent to the git host, and would put it there open. From
    /// the records of a closed repository going out until it has its place the file says so, for who makes it after a making
    /// that was cut off.
    pub(crate) fn making(&self, repository: &Repository) -> PathBuf {
        let owner = self.data.join("making").join(repository.owner());
        owner.join(repository.name())
    }

    /// Remove what an import or restore that was cut off left. One that still runs in another process is younger than a day.
    fn sweep_unfinished(&self) -> Result<(), StoreError> {
        let dir = self.unfinished();
        for entry in at("list", &dir, fs::read_dir(&dir))?.flatten() {
            let old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > Duration::from_hours(24)));
            if old {
                at("remove", &entry.path(), fs::remove_dir_all(entry.path()))?;
            }
        }
        Ok(())
    }

    /// The repositories of the store, sorted.
    ///
    /// # Errors
    /// When the store cannot be listed.
    pub fn repositories(&self) -> Result<Vec<Repository>, StoreError> {
        let mut found = Vec::new();
        let repos = self.repos();
        for owner in at("list", &repos, fs::read_dir(&repos))? {
            let owner = at("list", &repos, owner)?;
            for name in at("list", &owner.path(), fs::read_dir(owner.path()))? {
                let name = at("list", &owner.path(), name)?;
                let id = format!(
                    "{}/{}",
                    owner.file_name().to_string_lossy(),
                    name.file_name().to_string_lossy()
                );
                if name.path().join(".git").is_dir() {
                    found.push(Repository::parse(&id)?);
                }
            }
        }
        found.sort();
        Ok(found)
    }

    /// The folder of `repository`.
    ///
    /// # Errors
    /// [`StoreError::NotFound`]; [`StoreError::Unavailable`] when the folder cannot be looked at.
    pub fn folder(&self, repository: &Repository) -> Result<PathBuf, StoreError> {
        if self.has(repository)? {
            Ok(self.path(repository))
        } else {
            Err(self
                .hosting
                .awaited(repository)
                .unwrap_or(StoreError::NotFound))
        }
    }

    pub(crate) fn has(&self, repository: &Repository) -> Result<bool, StoreError> {
        let path = self.path(repository);
        at("read", &path, path.join(".git").try_exists())
    }

    fn turns(&self, repository: &Repository) -> Arc<Turns> {
        let mut locks = self.locks.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(locks.entry(repository.clone()).or_default())
    }

    /// Run with the folder held alone, as its last commit left it.
    pub(crate) fn exclusive<T>(
        &self,
        repository: &Repository,
        run: impl FnOnce(&Path) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let folder = self.folder(repository)?;
        let turns = self.turns(repository);
        let _foremost = turns.writes.lock();
        // a panic while it was held left the mark, which is what counts
        let _alone = turns.folder.write();
        let file = lock_file(&folder)?;
        at("lock", &folder, file.lock())?;
        if at("read", &folder, folder.join(MARK).try_exists())? {
            settle(&folder)?;
        }
        run(&folder)
    }

    /// Run with the folder held together with other readers.
    pub(crate) fn shared<T>(
        &self,
        repository: &Repository,
        run: impl FnOnce(&Path) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        loop {
            let folder = self.folder(repository)?;
            let turns = self.turns(repository);
            let reading = turns.folder.read();
            let file = lock_file(&folder)?;
            at("lock", &folder, file.lock_shared())?;
            if !at("read", &folder, folder.join(MARK).try_exists())? {
                return run(&folder);
            }
            drop(file);
            drop(reading);
            // the last write was cut off, or its rollback failed: it is put right first, or the read fails
            self.exclusive(repository, |_| Ok(()))?;
        }
    }

    /// Make the folder of `repository` with `build` and move it into place, whole or not at all.
    ///
    /// # Errors
    /// [`StoreError::Exists`] when the store has the repository, and what `build` answers.
    pub(crate) fn create<T>(
        &self,
        repository: &Repository,
        build: impl FnOnce(&Path) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let making = self.making(repository);
        if let Some(owner) = making.parent() {
            at("make", owner, fs::create_dir_all(owner))?;
        }
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).write(true);
        let note = at("open", &making, options.open(&making))?;
        // one that was killed holds nothing
        at("lock", &making, note.lock())?;
        let place = self.path(repository);
        if at("read", &place, place.try_exists())? {
            return Err(StoreError::Exists);
        }
        let new = self.unfinished().join(format!(
            "{}.{}.{}.{}",
            repository.owner(),
            repository.name(),
            std::process::id(),
            self.made.fetch_add(1, Ordering::Relaxed)
        ));
        at("make", &new, fs::create_dir(&new))?;
        let made = build(&new).and_then(|made| {
            let owner = self.repos().join(repository.owner());
            at("make", &owner, fs::create_dir_all(&owner))?;
            match fs::rename(&new, &place) {
                Ok(()) => {}
                // another process was faster
                Err(_) if place.exists() => return Err(StoreError::Exists),
                Err(cause) => return at("make", &place, Err(cause)),
            }
            sync(&owner)?;
            // the folder says it from here on
            if let Err(failure) = at("empty", &making, note.set_len(0)) {
                log_problem("the note of a making stays", &failure);
            }
            Ok(made)
        });
        if made.is_err() {
            // the sweep of a later start takes what stays
            drop(fs::remove_dir_all(&new));
        }
        made
    }
}

impl Store {
    /// [`Records::write`] whose commit no git host has to take.
    fn write_here(
        &self,
        repository: &Repository,
        commit: &str,
        writer: &Writer<'_>,
        operation: &str,
        files: &[Placed],
        run: &mut dyn FnMut(&Folder<'_>) -> bool,
    ) -> Result<u64, StoreError> {
        self.exclusive(repository, |folder| {
            mark(folder)?;
            let saved = place(folder, files).and_then(|there| {
                let keep = run(&Folder {
                    path: folder,
                    commit,
                    history: RECORDS_REF,
                });
                if !keep {
                    return Ok(None);
                }
                there.remove()?;
                let note = Note {
                    subject: operation,
                    writer: *writer,
                    trailers: &[("Canon-Operation", operation), ("Canon-Code", commit)],
                };
                // read before the commit: nothing that can fail comes after it, or a record that is there would be denied
                let before = revision(folder)?;
                let is_made = self.commit_folder(repository, folder, &note)?;
                Ok(Some(before + u64::from(is_made)))
            });
            if let Ok(Some(written)) = saved {
                if let Err(failure) = unmark(folder) {
                    // the next request puts the folder on its last commit, which is this one
                    log_problem("the mark of a write stays", &failure);
                }
                return Ok(written);
            }
            take_back(repository, folder);
            saved?;
            revision(folder)
        })
    }

    /// Commit the folder as it is: whether there was something to commit.
    fn commit_folder(
        &self,
        repository: &Repository,
        folder: &Path,
        note: &Note<'_>,
    ) -> Result<bool, StoreError> {
        let tip = records_tip(folder)?;
        let made = commit_of_folder(folder, RECORDS_REF, note)?;
        if let Some(made) = &made {
            self.ours.writes(repository, &tip, made);
            history(folder, &["update-ref", RECORDS_REF, made, &tip]).run()?;
        }
        Ok(made.is_some())
    }
}

impl Records for Store {
    fn repositories(&self) -> Result<Vec<Repository>, StoreError> {
        Store::repositories(self)
    }

    fn folder_path(&self, repository: &Repository) -> Option<PathBuf> {
        Some(self.path(repository))
    }

    fn read(
        &self,
        repository: &Repository,
        commit: &str,
        run: &mut dyn FnMut(&Folder<'_>),
    ) -> Result<u64, StoreError> {
        self.shared(repository, |folder| {
            run(&Folder {
                path: folder,
                commit,
                history: RECORDS_REF,
            });
            revision(folder)
        })
    }

    fn write(
        &self,
        repository: &Repository,
        commit: &str,
        writer: &Writer<'_>,
        operation: &str,
        files: &[Placed],
        run: &mut dyn FnMut(&Folder<'_>) -> bool,
    ) -> Result<u64, StoreError> {
        if let Some(host) = self.host_of(repository) {
            let job = Job {
                commit,
                writer,
                operation,
                files,
            };
            return self.write_on_host(host, repository, &job, run);
        }
        self.write_here(repository, commit, writer, operation, files, run)
    }

    fn try_out(
        &self,
        repository: &Repository,
        commit: &str,
        writer: &Writer<'_>,
        operation: &str,
        files: &[Placed],
        run: &mut dyn FnMut(&Folder<'_>),
    ) -> Result<u64, StoreError> {
        self.write_here(
            repository,
            commit,
            writer,
            operation,
            files,
            &mut |folder| {
                run(folder);
                false
            },
        )
    }

    fn on_host(&self, repository: &Repository) -> bool {
        self.host_of(repository).is_some()
    }

    fn works_key(&self, repository: &Repository) -> Result<String, StoreError> {
        let folder = self.folder(repository)?;
        let events = format!("{}/kind=work_event", paths::LEDGER_DIR);
        let lines = format!("{}/kind=directive_event", paths::LEDGER_DIR);
        // a spec root may lie outside of `.canon`, which the first list has
        let below = format!("{}/", paths::CANON_DIR);
        let lists: [&[&str]; 2] = [&[], &[&below, &events]];
        let mut key = String::new();
        let mut of_items = String::new();
        let mut has_lines = false;
        for named in lists {
            let args = ["ls-tree", RECORDS_REF, "--"].iter().chain(named);
            let listed = Git::new(&folder, args).text()?;
            for line in listed.lines() {
                let path = line.split_once('\t').map_or("", |(_, path)| path);
                // git lists what is beside the events too
                let beside = Path::new(path)
                    .strip_prefix(paths::LEDGER_DIR)
                    .ok()
                    .filter(|_| path != events && path != lines);
                has_lines |= path == lines;
                let into = match beside.map(|kind| kind.to_str().unwrap_or_default()) {
                    None if path == paths::CANON_DIR || NOT_OF_WORKS.contains(&path) => continue,
                    None => &mut key,
                    Some(kind) if OF_MILESTONES.contains(&kind) => &mut key,
                    Some(kind) if kind.is_empty() || NOT_OF_ITEMS.contains(&kind) => continue,
                    Some(_) => &mut of_items,
                };
                into.push_str(line);
                into.push('\n');
            }
        }
        if has_lines && has_settled(&folder, &lines)? {
            key.push_str(&of_items);
        }
        Ok(key)
    }

    fn ends(&self, repository: &Repository) -> Result<Ends, StoreError> {
        const CODE: &str = "refs/remotes/origin";
        let folder = self.folder(repository)?;
        let args = [
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            RECORDS_REF,
            CODE,
        ];
        let refs = Git::new(&folder, args).text()?;
        let of = |name: &str| {
            let mut lines = refs.lines();
            lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))
        };
        let branches = refs.lines().filter(|line| line.starts_with(CODE));
        let branches = branches.collect::<Vec<_>>().join("\n");
        let records = of(RECORDS_REF).unwrap_or_default();
        Ok(Ends {
            others: self.ours.others(repository, records),
            records: records.to_string(),
            code: of("refs/remotes/origin/HEAD")
                .unwrap_or_default()
                .to_string(),
            branches: crate::uploads::hex(digest(&SHA256, branches.as_bytes()).as_ref()),
        })
    }

    fn differs(
        &self,
        repository: &Repository,
        from: &str,
        to: &str,
    ) -> Result<Differs, StoreError> {
        let folder = self.folder(repository)?;
        let mut differs = Differs::default();
        if from == to {
            return Ok(differs);
        }
        differs.revision = revision_at(&folder, to)?;
        let args = [
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            from,
            to,
        ];
        let names = Git::new(&folder, args).run()?;
        for path in String::from_utf8_lossy(&names).split_terminator('\0') {
            note_file(&mut differs, path);
        }
        Ok(differs)
    }

    fn awaited(&self, repository: &Repository) -> Option<StoreError> {
        // a folder that cannot be looked at says so where it is used
        match self.has(repository) {
            Ok(false) => self.hosting.awaited(repository),
            _ => None,
        }
    }

    fn is_closed(&self, repository: &Repository) -> Result<bool, StoreError> {
        is_closed(&self.path(repository))
    }

    fn notice(&self, repository: &Repository) -> Option<String> {
        Store::notice(self, repository)
    }
}

/// Put the folder back to the last commit. When that fails the mark stays, so the next request tries again before it runs.
fn take_back(repository: &Repository, folder: &Path) {
    if let Err(failure) = settle(folder) {
        eprintln!(
            "{}",
            json!({"event": "rollback", "repository": repository.to_string(), "error": failure.to_string()})
        );
    }
}

/// Run a write in the folder and make its commit [`ASIDE`], on top of the one that lies there, else of the history; then put
/// the folder back to the history. The answer: the revision the run ended on, and whether it made a commit.
pub(crate) fn set_aside(
    repository: &Repository,
    folder: &Path,
    job: &Job<'_>,
    note: &Note<'_>,
    run: &mut dyn FnMut(&Folder<'_>) -> bool,
) -> Result<(u64, bool), StoreError> {
    let before = Git::new(folder, ["rev-parse", "--verify", "-q", ASIDE]).answer()?;
    let base = if before.is_some() { ASIDE } else { RECORDS_REF };
    mark(folder)?;
    let done = (|| {
        if before.is_some() {
            history(folder, &["read-tree", "--reset", "-u", ASIDE]).run()?;
        }
        let there = place(folder, job.files)?;
        let keep = run(&Folder {
            path: folder,
            commit: job.commit,
            history: base,
        });
        if keep {
            there.remove()?;
            if let Some(made) = commit_of_folder(folder, base, note)? {
                let revision = revision_at(folder, &made)?;
                // the last step that can fail: from here on the commit goes out with the next push
                let old = before.as_deref().unwrap_or_default();
                let moved = history(folder, &["update-ref", ASIDE, &made, old]).run();
                if let Err(failure) = moved {
                    // a git that was stopped may have moved it all the same
                    let now = Git::new(folder, ["rev-parse", "--verify", "-q", ASIDE])
                        .answer()
                        .map_err(|failure| StoreError::Unconfirmed(failure.to_string()))?;
                    if now.as_ref() != Some(&made) {
                        return Err(failure.into());
                    }
                }
                return Ok((revision, true));
            }
        }
        Ok((revision_at(folder, base)?, false))
    })();
    take_back(repository, folder);
    done
}

/// Put the folder, which is as the history left it, on the commit `to`, and the history with it.
pub(crate) fn put_on(folder: &Path, to: &str) -> Result<(), StoreError> {
    let tip = records_tip(folder)?;
    if tip == to {
        return Ok(());
    }
    mark(folder)?;
    history(folder, &["read-tree", "--reset", "-u", to]).run()?;
    history(folder, &["update-ref", RECORDS_REF, to, &tip]).run()?;
    unmark(folder)
}

/// Fill the files at `paths` anew that are still a pointer into git LFS although their file came since.
pub(crate) fn refill(folder: &Path, paths: &[String]) -> Result<(), StoreError> {
    let mut left = Vec::new();
    for path in paths {
        let path = folder.join(path);
        if path.is_file() && lfs::is_pointer(&path)? {
            left.push(path);
        }
    }
    if left.is_empty() {
        return Ok(());
    }
    mark(folder)?;
    for path in left {
        at("remove", &path, fs::remove_file(&path))?;
    }
    settle(folder)
}

/// Whether the repository in `folder` is closed.
pub(crate) fn is_closed(folder: &Path) -> Result<bool, StoreError> {
    let path = folder.join(CLOSED);
    at("read", &path, path.try_exists())
}

/// Close the repository in `folder`, or open it.
pub(crate) fn set_closed(folder: &Path, closed: bool) -> Result<(), StoreError> {
    let path = folder.join(CLOSED);
    if closed {
        at(
            "make",
            &path,
            File::create(&path).and_then(|file| file.sync_all()),
        )?;
    } else {
        at("remove", &path, fs::remove_file(&path))?;
    }
    sync(&folder.join(".git"))
}

fn lock_file(folder: &Path) -> Result<File, StoreError> {
    let path = folder.join(LOCK);
    at(
        "open",
        &path,
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path),
    )
}

/// Flush what `dir` lists.
fn sync(dir: &Path) -> Result<(), StoreError> {
    at("save", dir, File::open(dir).and_then(|dir| dir.sync_all()))
}

fn mark(folder: &Path) -> Result<(), StoreError> {
    let path = folder.join(MARK);
    at(
        "make",
        &path,
        File::create(&path).and_then(|file| file.sync_all()),
    )?;
    sync(&folder.join(".git"))
}

fn unmark(folder: &Path) -> Result<(), StoreError> {
    let path = folder.join(MARK);
    at("remove", &path, fs::remove_file(&path))
}

// ── the files that come with one run ──

/// The files placed for one run, and the folders made for them. Dropped without [`Placement::remove`] they stay for the
/// rollback, which the mark makes sure of.
struct Placement {
    files: Vec<PathBuf>,
    /// Parents before children.
    folders: Vec<PathBuf>,
}

impl Placement {
    fn remove(self) -> Result<(), StoreError> {
        for file in &self.files {
            at("remove", file, fs::remove_file(file))?;
        }
        for folder in self.folders.iter().rev() {
            at("remove", folder, fs::remove_dir(folder))?;
        }
        Ok(())
    }
}

fn place(folder: &Path, files: &[Placed]) -> Result<Placement, StoreError> {
    let mut placement = Placement {
        files: Vec::new(),
        folders: Vec::new(),
    };
    if files.is_empty() {
        return Ok(placement);
    }
    let roots = folder_places(folder)?.ok_or_else(|| unavailable("there is no canon.yaml"))?;
    for file in files {
        let invalid = |problem: &str| StoreError::Invalid {
            what: file.path.clone(),
            problem: problem.to_string(),
        };
        let named = Path::new(&file.path);
        let plain = named
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        if !plain || file.path.is_empty() {
            return Err(invalid(
                "is not a relative path inside the repository, such as `target/junit.xml`",
            ));
        }
        if named.starts_with(".git") || roots.iter().any(|root| named.starts_with(root)) {
            return Err(invalid(
                "lies where the records are kept; give the file another path",
            ));
        }
        let mut dir = folder.to_path_buf();
        for part in named.parent().into_iter().flat_map(Path::components) {
            dir.push(part);
            match fs::create_dir(&dir) {
                Ok(()) => placement.folders.push(dir.clone()),
                Err(_) if dir.is_dir() => {}
                Err(_) if dir.exists() => {
                    return Err(invalid("lies below another file of the request"));
                }
                Err(cause) => return at("make", &dir, Err(cause)),
            }
        }
        let path = folder.join(named);
        if path.symlink_metadata().is_ok() {
            return Err(invalid("is the path of another file"));
        }
        at("place", &path, fs::copy(&file.source, &path))?;
        placement.files.push(path);
    }
    Ok(placement)
}

pub(crate) const CANON_YAML: &str = "canon.yaml";

/// `path` as git names it, when it is a place inside the repository.
pub(crate) fn inside(path: &str) -> Option<PathBuf> {
    let clean: PathBuf = Path::new(path)
        .components()
        .filter(|part| *part != Component::CurDir)
        .collect();
    let plain = clean
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    (plain && !clean.as_os_str().is_empty() && !paths::names_git_folder(&clean)).then_some(clean)
}

/// [`record_places`] of the settings and the profile that are in `folder`; `None` when it has no `canon.yaml`.
fn folder_places(folder: &Path) -> Result<Option<Vec<String>>, StoreError> {
    let read = |name: &str| {
        let path = folder.join(name);
        match fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(cause) => at("read", &path, Err(cause)),
        }
    };
    let Some(settings) = read(CANON_YAML)? else {
        return Ok(None);
    };
    record_places(&settings, read(paths::PROJECT_FILE)?.as_deref()).map(Some)
}

/// Where the settings `canon_yaml` and the profile `project` (the text of `canon.project.yaml`, when there is one) keep
/// records: the two files, `.canon`, and each spec root, the workflow folder, the scale file and the vocabulary folder that
/// is outside `.canon`.
pub(crate) fn record_places(
    canon_yaml: &str,
    project: Option<&str>,
) -> Result<Vec<String>, StoreError> {
    let invalid = |what: String, problem: String| StoreError::Invalid { what, problem };
    let settings: serde_yaml::Value = serde_yaml::from_str(canon_yaml)
        .map_err(|cause| invalid(CANON_YAML.to_string(), format!("is not YAML: {cause}")))?;
    let mut places = vec![
        CANON_YAML.to_string(),
        paths::CANON_DIR.to_string(),
        paths::PROJECT_FILE.to_string(),
    ];
    for (setting, value) in paths::named_places(&settings) {
        let Some(clean) = inside(value) else {
            return Err(invalid(
                format!("{CANON_YAML} `{setting}`"),
                format!("names `{value}`, which is not inside the repository"),
            ));
        };
        // canon reads or writes the others too, though no record of the folder's lies there
        let kept = matches!(
            setting,
            "specs.roots[].root" | "workflows.root" | "workflows.scale"
        );
        if kept && !clean.starts_with(paths::CANON_DIR) {
            places.push(clean.to_string_lossy().into_owned());
        }
    }
    // a profile that does not read is canon's to say, as in local mode, and its folder is the usual one
    if let Some(value) = project.and_then(named_vocab_dir) {
        let Some(clean) = inside(&value) else {
            return Err(invalid(
                format!("{} `vocabDir`", paths::PROJECT_FILE),
                format!("names `{value}`, which is not a folder inside the repository"),
            ));
        };
        if !clean.starts_with(paths::CANON_DIR) {
            places.push(clean.to_string_lossy().into_owned());
        }
    }
    Ok(places)
}

// ── the history ──

/// What a commit of the history says.
pub(crate) struct Note<'a> {
    pub subject: &'a str,
    pub writer: Writer<'a>,
    pub trailers: &'a [(&'a str, &'a str)],
}

/// One line, for a git identity or a trailer.
fn line(text: &str) -> String {
    let clean: String = text
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        "canon-server".to_string()
    } else {
        clean.to_string()
    }
}

/// About how many records `folder` holds, without reading one: each file of the history is one, by the count in the head of its
/// index, and evidence is a line of [`EVIDENCE_LINE`] bytes in a file of many. `None` when it cannot be told.
pub(crate) fn records_held(folder: &Path) -> Option<u64> {
    let mut head = [0; 12];
    File::open(folder.join(INDEX))
        .and_then(|mut index| index.read_exact(&mut head))
        .ok()?;
    let [b'D', b'I', b'R', b'C', _, _, _, _, count @ ..] = head else {
        return None;
    };
    let mut bytes = 0_u64;
    for side in [paths::LEDGER_DIR, ARCHIVE_DIR] {
        bytes += bytes_below(&folder.join(side).join("kind=evidence")).ok()?;
    }
    Some(u64::from(u32::from_be_bytes(count)) + bytes / EVIDENCE_LINE)
}

/// The bytes of the files below `folder`; none where there is no such folder.
fn bytes_below(folder: &Path) -> io::Result<u64> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        entries => entries?,
    };
    let mut bytes = 0;
    for entry in entries {
        let entry = entry?;
        bytes += if entry.file_type()?.is_dir() {
            bytes_below(&entry.path())?
        } else {
            entry.metadata()?.len()
        };
    }
    Ok(bytes)
}

/// A git call on the history's index, whose objects and refs are on the disk when it returns.
pub(crate) fn history(folder: &Path, args: &[&str]) -> Git {
    Git::new(folder, args)
        .env("GIT_INDEX_FILE", folder.join(INDEX))
        .config("core.fsync", "committed,loose-object,reference")
        .config("core.fsyncMethod", "batch")
}

/// The last commit of the history.
pub(crate) fn records_tip(folder: &Path) -> Result<String, StoreError> {
    let commit = format!("{RECORDS_REF}^{{commit}}");
    Ok(Git::new(folder, ["rev-parse", "--verify", &commit]).text()?)
}

/// How many writes the history holds; the import is the first.
pub(crate) fn revision(folder: &Path) -> Result<u64, StoreError> {
    revision_at(folder, RECORDS_REF)
}

/// [`revision`] of the history that ends in `end`. A commit somebody made by hand has no number: it is one more than the
/// commit before it.
pub(crate) fn revision_at(folder: &Path, end: &str) -> Result<u64, StoreError> {
    let format = format!("--format=%(trailers:key={REVISION},valueonly,separator=%x2C)");
    let number = |count: &str| -> Result<Option<u64>, StoreError> {
        let args = ["log", "--first-parent", "-n", count, &format, end, "--"];
        let text = Git::new(folder, args).run()?;
        let text = String::from_utf8_lossy(&text);
        Ok(text
            .lines()
            .zip(0..)
            .find_map(|(line, after)| Some(line.trim().parse::<u64>().ok()? + after)))
    };
    let found = match number("1")? {
        Some(found) => Some(found),
        None => number("1000")?,
    };
    found.ok_or_else(|| unavailable("the last commits of the records have no revision"))
}

/// Have git know the attached files that it holds whole, because they are older than `attachments: lfs`. On a volume that was
/// filled or copied it reads a file again, and the filter of git LFS would put a pointer to each of them into the next write.
fn keep_whole(folder: &Path) -> Result<(), StoreError> {
    if !lfs::takes_attached(folder)? {
        return Ok(());
    }
    let args = [
        "diff-files",
        "--raw",
        "--no-abbrev",
        "--diff-filter=M",
        "-z",
        "--",
        paths::ARTIFACTS_SHA256_DIR,
    ];
    let unknown = history(folder, &args).run()?;
    let unknown = String::from_utf8_lossy(&unknown);
    // `:<mode> <mode> <blob> <blob> M` and the path, each with a NUL after it
    let mut fields = unknown.split_terminator('\0');
    let mut files = Vec::new();
    while let (Some(facts), Some(path)) = (fields.next(), fields.next()) {
        files.push((facts.split(' ').nth(2).unwrap_or_default(), path));
    }
    let pointers = lfs::pointers(folder, files.iter().map(|(blob, _)| *blob))?;
    files.retain(|(blob, _)| !pointers.contains_key(*blob));
    if files.is_empty() {
        return Ok(());
    }
    let whole: String = files.iter().map(|(_, path)| format!("{path}\0")).collect();
    // git trusts no file that is as young as its index, so the index has to be written anew also when nothing in it changes
    let args = ["update-index", "--force-write-index", "-z", "--stdin"];
    lfs::unfiltered(history(folder, &args)).stdin(whole).run()?;
    Ok(())
}

/// The git tree of the folder as it is, without [`LEFT_OUT`].
pub(crate) fn folder_tree(folder: &Path) -> Result<String, StoreError> {
    keep_whole(folder)?;
    let mut add = vec!["add", "-A", "-f", "--", "."];
    let left_out: Vec<String> = LEFT_OUT
        .iter()
        .map(|path| format!(":(exclude,top){path}"))
        .chain([format!(":(exclude,top,glob){HALF_WRITTEN}")])
        .collect();
    add.extend(left_out.iter().map(String::as_str));
    history(folder, &add).run()?;
    Ok(history(folder, &["write-tree"]).text()?)
}

/// The folder as it is as a commit on top of `base`, which no ref names yet; `None` when it is as `base` left it.
fn commit_of_folder(
    folder: &Path,
    base: &str,
    note: &Note<'_>,
) -> Result<Option<String>, StoreError> {
    // no commit takes settings that name a place outside the folder, however they came to stand there
    folder_places(folder)?;
    let tree = folder_tree(folder)?;
    let named = |what: &str| Git::new(folder, ["rev-parse", &format!("{base}^{{{what}}}")]).text();
    if tree == named("tree")? {
        return Ok(None);
    }
    let parent = named("commit")?;
    let made = commit_object(folder, &tree, &parent, revision_at(folder, base)? + 1, note)?;
    lfs::save(folder, &[&made, &format!("^{parent}")])?;
    Ok(Some(made))
}

/// Make `tree` the next commit of the history, on top of `parent`.
pub(crate) fn commit_tree(
    folder: &Path,
    tree: &str,
    parent: &str,
    revision: u64,
    note: &Note<'_>,
) -> Result<(), StoreError> {
    let commit = commit_object(folder, tree, parent, revision, note)?;
    // the first commit makes the ref; each later one must follow the commit it was built on
    let old = if revision == 1 { "" } else { parent };
    history(folder, &["update-ref", RECORDS_REF, &commit, old]).run()?;
    Ok(())
}

/// The commit of `tree` on top of `parent`, which no ref names yet.
pub(crate) fn commit_object(
    folder: &Path,
    tree: &str,
    parent: &str,
    revision: u64,
    note: &Note<'_>,
) -> Result<String, StoreError> {
    let writer = &note.writer;
    let mut message = format!("{}\n\n{REVISION}: {revision}\n", line(note.subject));
    let who = [
        ("Canon-Token", writer.token),
        ("Canon-Actor", writer.actor),
        ("Canon-Session", writer.session),
    ];
    for (key, value) in note.trailers.iter().chain(&who) {
        if !value.is_empty() {
            message.push_str(&format!("{key}: {}\n", line(value)));
        }
    }
    let author = if writer.actor.is_empty() {
        writer.token
    } else {
        writer.actor
    };
    Ok(
        history(folder, &["commit-tree", tree, "-p", parent, "-F", "-"])
            .env("GIT_AUTHOR_NAME", line(author))
            .env("GIT_AUTHOR_EMAIL", "actor@canon.invalid")
            .env("GIT_COMMITTER_NAME", line(writer.token))
            .env("GIT_COMMITTER_EMAIL", "token@canon.invalid")
            .stdin(message)
            .text()?,
    )
}

/// Put the folder back to the last commit of the history: a changed file is restored, everything the history does not hold
/// goes, [`LEFT_OUT`] stays. Then the mark goes. Only files that differ are written.
pub(crate) fn settle(folder: &Path) -> Result<(), StoreError> {
    outlive_orphans(folder)?;
    // a git process killed with the server leaves its lock files behind; nobody else can hold them now
    for stale in [
        format!("{INDEX}.lock"),
        format!(".git/{RECORDS_REF}.lock"),
        format!(".git/{ASIDE}.lock"),
        ".git/packed-refs.lock".to_string(),
    ] {
        drop(fs::remove_file(folder.join(stale)));
    }
    let restore = || history(folder, &["read-tree", "--reset", "-u", RECORDS_REF]).run();
    if restore().is_err() {
        // a damaged index is only a cache of the last commit
        drop(fs::remove_file(folder.join(INDEX)));
        restore()?;
    }
    let mut clean = vec!["clean", "-ffdxq"];
    let kept: Vec<String> = LEFT_OUT.iter().map(|path| format!("/{path}")).collect();
    for path in &kept {
        clean.extend(["-e", path]);
    }
    history(folder, &clean).run()?;
    match fs::remove_file(folder.join(MARK)) {
        Err(cause) if cause.kind() != io::ErrorKind::NotFound => {
            at("remove", &folder.join(MARK), Err(cause))
        }
        _ => Ok(()),
    }
}

/// Wait for a canon process that outlived its server: it holds canon's own write lock until it ends.
fn outlive_orphans(folder: &Path) -> Result<(), StoreError> {
    let path = folder.join(paths::REPO_WRITE_LOCK_FILE);
    let Ok(file) = OpenOptions::new().write(true).open(&path) else {
        return Ok(());
    };
    let deadline = Instant::now() + ORPHAN;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::Error(cause)) => return at("lock", &path, Err(cause)),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(fs::TryLockError::WouldBlock) => {
                return Err(unavailable(
                    "a canon process of an earlier write still runs in the repository's folder",
                ));
            }
        }
    }
}

/// Remove the lock files on refs that a killed git left: older than any call may run, so nobody holds them. A problem is
/// logged, and the next look tries again.
pub(crate) fn unlock(repository: &Repository, folder: &Path) {
    let old = |path: &Path| {
        path.metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > LOCAL))
    };
    let git = folder.join(".git");
    let mut left = vec![git.join("packed-refs.lock")];
    let mut folders = vec![git.join("refs")];
    while let Some(dir) = folders.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(path);
            } else if path.extension().is_some_and(|end| end == "lock") {
                left.push(path);
            }
        }
    }
    for path in left.iter().filter(|path| old(path)) {
        let error = fs::remove_file(path).err().map(|cause| cause.to_string());
        eprintln!(
            "{}",
            json!({"event": "unlock", "repository": repository.to_string(), "error": error})
        );
    }
}

// ── making and comparing folders ──

/// The empty git folder of a repository: no hook, no conversion of a file's bytes but that of git LFS, no clean-up behind a
/// request's back.
pub(crate) fn init(folder: &Path, origin: &str) -> Result<(), StoreError> {
    Git::new(
        folder,
        ["init", "-q", "--template=", "--initial-branch=main"],
    )
    .run()?;
    lfs::set_up(folder)?;
    for (key, value) in [
        ("core.autocrlf", "false"),
        ("core.hooksPath", "/dev/null"),
        ("gc.auto", "0"),
        ("maintenance.auto", "false"),
        ("remote.origin.url", origin),
    ] {
        Git::new(folder, ["config", key, value]).run()?;
    }
    Ok(())
}

/// One file of a git tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// `100644` or `100755` for a file.
    pub mode: String,
    pub blob: String,
    pub path: String,
}

/// The files of `treeish` below `places` (every file when empty).
pub(crate) fn entries(
    folder: &Path,
    treeish: &str,
    places: &[String],
) -> Result<Vec<Entry>, StoreError> {
    let mut args = vec!["ls-tree", "-r", "-z", "--full-tree", treeish, "--"];
    args.extend(places.iter().map(String::as_str));
    let listed = Git::new(folder, args)
        .env("GIT_LITERAL_PATHSPECS", "1")
        .run()?;
    let listed = String::from_utf8(listed)
        .map_err(|_not_text| unavailable("a record's file name is not UTF-8"))?;
    listed
        .split_terminator('\0')
        .map(|entry| {
            let (facts, path) = entry
                .split_once('\t')
                .ok_or_else(|| unavailable("git ls-tree gave a line without a path"))?;
            let mut facts = facts.split(' ');
            let mode = facts.next().unwrap_or_default().to_string();
            let blob = facts.nth(1).unwrap_or_default().to_string();
            Ok(Entry {
                mode,
                blob,
                path: path.to_string(),
            })
        })
        .collect()
}

/// Read every file of `entries` below `dir` again and compare its hash with the one git has: the paths that differ or are
/// not there. A file in git LFS has the hash its pointer names, or is that pointer still. `folder` is the git folder the
/// entries are of.
pub(crate) fn differing(
    folder: &Path,
    dir: &Path,
    entries: &[Entry],
) -> Result<Vec<String>, StoreError> {
    let (there, mut wrong): (Vec<&Entry>, Vec<&Entry>) = entries
        .iter()
        .partition(|entry| dir.join(&entry.path).is_file());
    let mut names = String::new();
    for entry in &there {
        names.push_str(&format!("{}\n", dir.join(&entry.path).display()));
    }
    let hashes = Git::new(folder, ["hash-object", "--no-filters", "--stdin-paths"])
        .stdin(names)
        .text()?;
    let mut hashes = hashes.lines();
    wrong.extend(
        there
            .into_iter()
            .filter(|entry| hashes.next() != Some(entry.blob.as_str())),
    );
    let pointers = lfs::pointers(folder, wrong.iter().map(|entry| entry.blob.as_str()))?;
    let mut differ = Vec::new();
    for entry in wrong {
        let path = dir.join(&entry.path);
        let same = match pointers.get(&entry.blob) {
            Some(pointer) if path.is_file() => pointer.is_at(&path)?,
            _ => false,
        };
        if !same {
            differ.push(entry.path.clone());
        }
    }
    Ok(differ)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    use super::*;

    #[test]
    fn a_file_that_differs_counts_for_what_an_answer_about_works_reads_of_it() {
        let of = |path: &str| {
            let mut differs = Differs::default();
            note_file(&mut differs, path);
            (
                differs.works.into_iter().collect::<Vec<_>>().join(","),
                differs.evidence,
                differs.grounds,
            )
        };
        let nothing = (String::new(), false, false);
        assert_eq!(
            of(".canon/ledger/kind=work_event/work=w1/w1_a.json"),
            ("work=w1".to_string(), false, false)
        );
        assert_eq!(
            of(".canon/ledger/kind=evidence/month=2026-12/a.jsonl"),
            (String::new(), true, false)
        );
        assert_eq!(of(".canon/ledger/kind=run/a.json"), nothing);
        assert_eq!(of(".canon/migrate/idempotency/server/a.json"), nothing);
        assert_eq!(of(".canon/archive/kind=review/a.json"), nothing);
        for ground in [
            "canon.yaml",
            ".canon/policy.yaml",
            ".canon/policy.approval.json",
            "spec/roadmap.json",
            ".canon/specs/a.feature",
            ".canon/ledger/kind=item_event/a.json",
        ] {
            assert_eq!(of(ground), (String::new(), false, true), "{ground}");
        }
    }

    #[test]
    fn a_line_of_evidence_is_counted_as_a_record_whatever_file_it_stands_in() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        assert_eq!(records_held(folder), None);
        let index = [b"DIRC".as_slice(), &[0, 0, 0, 2, 0, 0, 0, 7]].concat();
        fs::create_dir_all(folder.join(".git")).unwrap();
        fs::write(folder.join(INDEX), index).unwrap();
        assert_eq!(records_held(folder), Some(7));
        for (side, lines) in [("ledger", 3), ("archive", 5)] {
            let month = folder.join(format!(".canon/{side}/kind=evidence/month=2026-12"));
            fs::create_dir_all(&month).unwrap();
            fs::write(month.join("a.jsonl"), vec![b'x'; 800 * lines]).unwrap();
        }
        assert_eq!(records_held(folder), Some(15));
    }

    /// Three go on without a gap on one side, and one comes on the other: how many turns they had before it had its own.
    fn turns_before(store: &Store, widget: &Repository, crowd_writes: bool) -> usize {
        const LONGEST: usize = 3000;
        let turn = |writes: bool, run: &dyn Fn()| {
            let run = |_: &Path| {
                run();
                Ok(())
            };
            if writes {
                store.exclusive(widget, run).unwrap();
            } else {
                store.shared(widget, run).unwrap();
            }
        };
        let (turns, is_over) = (AtomicUsize::new(0), AtomicBool::new(false));
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    while !is_over.load(Ordering::SeqCst) && turns.load(Ordering::SeqCst) < LONGEST
                    {
                        turn(crowd_writes, &|| {
                            std::thread::sleep(Duration::from_millis(2));
                            turns.fetch_add(1, Ordering::SeqCst);
                        });
                    }
                });
            }
            while turns.load(Ordering::SeqCst) < 10 {
                std::thread::yield_now();
            }
            let before = turns.load(Ordering::SeqCst);
            let had = AtomicUsize::new(0);
            turn(!crowd_writes, &|| {
                had.store(turns.load(Ordering::SeqCst), Ordering::SeqCst);
            });
            is_over.store(true, Ordering::SeqCst);
            had.load(Ordering::SeqCst) - before
        })
    }

    #[test]
    fn a_read_waits_for_one_write_or_two_however_many_stand_in_the_queue() {
        const QUEUE: usize = 12;
        let data = tempfile::tempdir().unwrap();
        let store = Store::open(data.path()).unwrap();
        let widget = Repository::parse("acme/widget").unwrap();
        fs::create_dir_all(store.path(&widget).join(".git")).unwrap();
        let (asked, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let wait_for = |asking: usize| {
            while asked.load(Ordering::SeqCst) < asking {
                std::thread::yield_now();
            }
            // the last one has said that it will ask and may not stand in the queue yet
            std::thread::sleep(Duration::from_millis(100));
        };
        let before = std::thread::scope(|scope| {
            let (store, widget) = (&store, &widget);
            let (asked, done, wait_for) = (&asked, &done, &wait_for);
            let first = scope.spawn(move || {
                let run = |_: &Path| {
                    asked.fetch_add(1, Ordering::SeqCst);
                    // it is over when the whole queue and the read behind it stand there
                    wait_for(QUEUE + 2);
                    done.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                };
                store.exclusive(widget, run).unwrap();
            });
            wait_for(1);
            for _ in 0..QUEUE {
                scope.spawn(move || {
                    asked.fetch_add(1, Ordering::SeqCst);
                    let run = |_: &Path| {
                        std::thread::sleep(Duration::from_millis(50));
                        done.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    };
                    store.exclusive(widget, run).unwrap();
                });
            }
            wait_for(QUEUE + 1);
            asked.fetch_add(1, Ordering::SeqCst);
            let before = store
                .shared(widget, |_| Ok(done.load(Ordering::SeqCst)))
                .unwrap();
            first.join().unwrap();
            before
        });
        assert!((1..=2).contains(&before), "{before} writes went first");
        assert_eq!(done.load(Ordering::SeqCst), QUEUE + 1);
    }

    #[test]
    fn neither_reads_nor_writes_are_passed_over_while_the_others_go_on() {
        let data = tempfile::tempdir().unwrap();
        let store = Store::open(data.path()).unwrap();
        let widget = Repository::parse("acme/widget").unwrap();
        fs::create_dir_all(store.path(&widget).join(".git")).unwrap();
        for crowd_writes in [true, false] {
            let turns = turns_before(&store, &widget, crowd_writes);
            // those that stood there already, and what the machine lets by until the one has asked
            assert!(turns < 100, "crowd_writes {crowd_writes}: {turns}");
        }
    }

    #[test]
    fn a_root_outside_the_repository_is_refused_and_one_inside_canon_needs_no_place_of_its_own() {
        let yaml = |root: &str| format!("specs:\n  roots:\n    - {{id: a, root: {root}}}\n");
        assert_eq!(
            record_places(&yaml("./specs/web"), None).unwrap(),
            ["canon.yaml", ".canon", "canon.project.yaml", "specs/web"]
        );
        assert_eq!(
            record_places(&yaml(".canon/specs"), None).unwrap(),
            ["canon.yaml", ".canon", "canon.project.yaml"]
        );
        for outside in [
            "specs: {roots: [{id: a, former_roots: [../specs]}]}\n",
            "learn: {root: ../learn}\n",
            "learn: {demotion: {strategies_root: /strategies}}\n",
            "roadmap: {path: ../roadmap.json}\n",
            "roadmap: {status_path: a/.GIT/status.json}\n",
            "plans: {sources: [{dialect: any, root: ../plans}]}\n",
            "briefs: {require_refs: {modules: {map: ../map.md#modules}}}\n",
        ] {
            assert!(
                matches!(
                    record_places(outside, None),
                    Err(StoreError::Invalid { .. })
                ),
                "{outside}"
            );
        }
        for outside in ["../specs", "/specs", ".", ".git/x"] {
            assert!(
                matches!(
                    record_places(&yaml(outside), None),
                    Err(StoreError::Invalid { .. })
                ),
                "{outside}"
            );
        }
    }
}
