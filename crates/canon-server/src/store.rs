//! Where the records live: one git folder per repository, `<data>/repos/<owner>/<name>/`.
//!
//! - The folder holds the server's `canon.yaml` and `.canon/` (and spec or workflow folders outside it). `.git` holds the
//!   product's commits. No product file is checked out, so **everything in the folder is a record** unless [`LEFT_OUT`]
//!   names it.
//! - The records' own history is [`RECORDS_REF`], one commit per write, on top of the product commit the records came with.
//!   It has an index of its own ([`INDEX`]); the folder's `HEAD` and index are never used for it.
//! - Writes run alone, reads share ([`Store::exclusive`], [`Store::shared`]): in the process by a lock that lets no reader
//!   overtake a waiting writer, between processes (`canon-server backup` beside `serve`) by an OS lock on [`LOCK`].
//! - A write leaves [`MARK`] while it runs. A folder that has the mark when the lock is taken, or when the server starts, is
//!   put back to the last commit first ([`settle`]), so a write counts from the moment its commit is made and not before.
//!
//! A repository is made in `<data>/new/` and moved into place whole ([`Store::create`]).

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use canon_model::paths;
use serde_json::json;

use crate::git::{Git, GitError};
use crate::run::{Folder, Placed, Records, Repository, StoreError, Writer, RECORDS_REF};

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

/// The index of the history, kept so that a commit reads only the files that changed.
const INDEX: &str = ".git/canon-records.index";
/// There while a write runs.
const MARK: &str = ".git/canon-writing";
/// The file the OS lock is on.
const LOCK: &str = ".git/canon-store.lock";

/// How long a rollback waits for a canon process that outlived the server that started it: the longest a run may take.
const ORPHAN: Duration = Duration::from_secs(65);

/// The key of the commit message that counts the writes.
const REVISION: &str = "Canon-Revision";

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

/// The records of every repository of one server.
#[derive(Debug)]
pub struct Store {
    data: PathBuf,
    locks: Mutex<HashMap<Repository, Arc<RwLock<()>>>>,
    made: AtomicU64,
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
        };
        for dir in [store.repos(), store.unfinished()] {
            at("make", &dir, fs::create_dir_all(&dir))?;
        }
        store.sweep_unfinished()?;
        for repository in store.repositories()? {
            if !store.path(&repository).join(MARK).exists() {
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

    fn repos(&self) -> PathBuf {
        self.data.join("repos")
    }

    fn unfinished(&self) -> PathBuf {
        self.data.join("new")
    }

    fn path(&self, repository: &Repository) -> PathBuf {
        self.repos()
            .join(repository.owner())
            .join(repository.name())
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
        let path = self.path(repository);
        if at("read", &path, path.join(".git").try_exists())? {
            Ok(path)
        } else {
            Err(StoreError::NotFound)
        }
    }

    fn lock(&self, repository: &Repository) -> Arc<RwLock<()>> {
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
        let lock = self.lock(repository);
        // a panic while it was held left the mark, which is what counts
        let _alone = lock.write().unwrap_or_else(PoisonError::into_inner);
        let file = lock_file(&folder)?;
        at("lock", &folder, file.lock())?;
        if at("read", &folder, folder.join(MARK).try_exists())? {
            settle(&folder)?;
        }
        run(&folder)
    }

    /// Run with the folder held together with other readers.
    fn shared<T>(
        &self,
        repository: &Repository,
        run: impl FnOnce(&Path) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        loop {
            let folder = self.folder(repository)?;
            let lock = self.lock(repository);
            let reading = lock.read().unwrap_or_else(PoisonError::into_inner);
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
            Ok(made)
        });
        if made.is_err() {
            // the sweep of a later start takes what stays
            drop(fs::remove_dir_all(&new));
        }
        made
    }
}

impl Records for Store {
    fn repositories(&self) -> Result<Vec<Repository>, StoreError> {
        Store::repositories(self)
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
        self.exclusive(repository, |folder| {
            mark(folder)?;
            let saved = place(folder, files).and_then(|there| {
                let keep = run(&Folder {
                    path: folder,
                    commit,
                });
                if !keep {
                    return Ok(false);
                }
                there.remove()?;
                // no commit takes settings that name a place outside the folder, however they came to stand there
                let settings = folder.join(CANON_YAML);
                match fs::read_to_string(&settings) {
                    Ok(text) => drop(record_places(&text)?),
                    Err(cause) if cause.kind() == io::ErrorKind::NotFound => {}
                    Err(cause) => return at("read", &settings, Err(cause)),
                }
                let note = Note {
                    subject: operation,
                    writer: *writer,
                    trailers: &[("Canon-Operation", operation), ("Canon-Code", commit)],
                };
                commit_folder(folder, &note)?;
                Ok(true)
            });
            if matches!(saved, Ok(true)) {
                unmark(folder)?;
            } else if let Err(failure) = settle(folder) {
                // the mark stays, so the next request tries again before it runs
                eprintln!(
                    "{}",
                    json!({"event": "rollback", "repository": repository.to_string(), "error": failure.to_string()})
                );
            }
            saved?;
            revision(folder)
        })
    }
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
    let settings = folder.join(CANON_YAML);
    let roots = record_places(&at("read", &settings, fs::read_to_string(&settings))?)?;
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
                    return Err(invalid("lies below another file of the request"))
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

/// Where the settings `canon_yaml` keep records: `canon.yaml`, `.canon`, and each spec root, the workflow folder and the
/// scale file that is outside `.canon`.
pub(crate) fn record_places(canon_yaml: &str) -> Result<Vec<String>, StoreError> {
    let invalid = |what: String, problem: String| StoreError::Invalid { what, problem };
    let settings: serde_yaml::Value = serde_yaml::from_str(canon_yaml)
        .map_err(|cause| invalid(CANON_YAML.to_string(), format!("is not YAML: {cause}")))?;
    let mut places = vec![CANON_YAML.to_string(), paths::CANON_DIR.to_string()];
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
    let format = format!("--format=%(trailers:key={REVISION},valueonly)");
    let text = Git::new(folder, ["log", "-1", &format, RECORDS_REF, "--"]).text()?;
    text.parse()
        .map_err(|_unparsed| unavailable("the last commit of the records has no revision"))
}

/// The git tree of the folder as it is, without [`LEFT_OUT`].
pub(crate) fn folder_tree(folder: &Path) -> Result<String, StoreError> {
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

/// Commit the folder as it is; nothing when it is as the last commit left it.
fn commit_folder(folder: &Path, note: &Note<'_>) -> Result<(), StoreError> {
    let tree = folder_tree(folder)?;
    let tip = records_tip(folder)?;
    let held = Git::new(folder, ["rev-parse", &format!("{tip}^{{tree}}")]).text()?;
    if tree != held {
        commit_tree(folder, &tree, &tip, revision(folder)? + 1, note)?;
    }
    Ok(())
}

/// Make `tree` the next commit of the history, on top of `parent`.
pub(crate) fn commit_tree(
    folder: &Path,
    tree: &str,
    parent: &str,
    revision: u64,
    note: &Note<'_>,
) -> Result<(), StoreError> {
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
    let commit = history(folder, &["commit-tree", tree, "-p", parent, "-F", "-"])
        .env("GIT_AUTHOR_NAME", line(author))
        .env("GIT_AUTHOR_EMAIL", "actor@canon.invalid")
        .env("GIT_COMMITTER_NAME", line(writer.token))
        .env("GIT_COMMITTER_EMAIL", "token@canon.invalid")
        .stdin(message)
        .text()?;
    // the first commit makes the ref; each later one must follow the commit it was built on
    let old = if revision == 1 { "" } else { parent };
    history(folder, &["update-ref", RECORDS_REF, &commit, old]).run()?;
    Ok(())
}

/// Put the folder back to the last commit of the history: a changed file is restored, everything the history does not hold
/// goes, [`LEFT_OUT`] stays. Then the mark goes. Only files that differ are written.
pub(crate) fn settle(folder: &Path) -> Result<(), StoreError> {
    outlive_orphans(folder)?;
    // a git process killed with the server leaves its lock files behind; nobody else can hold them now
    for stale in [
        format!("{INDEX}.lock"),
        format!(".git/{RECORDS_REF}.lock"),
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
                ))
            }
        }
    }
}

// ── making and comparing folders ──

/// The empty git folder of a repository: no hook, no conversion of a file's bytes, no clean-up behind a request's back.
pub(crate) fn init(folder: &Path, origin: &str) -> Result<(), StoreError> {
    Git::new(
        folder,
        ["init", "-q", "--template=", "--initial-branch=main"],
    )
    .run()?;
    let info = folder.join(".git/info");
    at("make", &info, fs::create_dir_all(&info))?;
    let attributes = info.join("attributes");
    at(
        "write",
        &attributes,
        fs::write(
            &attributes,
            "* -text -filter -ident -working-tree-encoding\n",
        ),
    )?;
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
/// not there. `folder` is any git folder of the same hash.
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
    Ok(wrong.into_iter().map(|entry| entry.path.clone()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_outside_the_repository_is_refused_and_one_inside_canon_needs_no_place_of_its_own() {
        let yaml = |root: &str| format!("specs:\n  roots:\n    - {{id: a, root: {root}}}\n");
        assert_eq!(
            record_places(&yaml("./specs/web")).unwrap(),
            ["canon.yaml", ".canon", "specs/web"]
        );
        assert_eq!(
            record_places(&yaml(".canon/specs")).unwrap(),
            ["canon.yaml", ".canon"]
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
                matches!(record_places(outside), Err(StoreError::Invalid { .. })),
                "{outside}"
            );
        }
        for outside in ["../specs", "/specs", ".", ".git/x"] {
            assert!(
                matches!(
                    record_places(&yaml(outside)),
                    Err(StoreError::Invalid { .. })
                ),
                "{outside}"
            );
        }
    }
}
