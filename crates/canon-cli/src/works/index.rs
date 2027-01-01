//! What the database of the works holds of one repository, read from its records and its code.
//!
//! # What is read again
//! A work has a folder of its own under `kind=work_event/`. The database remembers of each folder the names, sizes and times of
//! its files, so a run reads the folders that changed and no other. The items are read each time and written when they differ.
//!
//! A folder with a young file is read each time, since a rewrite could keep the file's time. It is written only when it says
//! something else, and once more when its files are old enough to be told by their times, so an index that is brought up to
//! date twice in a row is the same file.
//!
//! Listing the folders costs every file of every work, so a server names the state of the records and the code it lets a run
//! read. The database notes the name when it holds all of that state, and a run that is told the same name lists nothing. A run
//! without a name takes the note away before it writes.
//!
//! # What does not read
//! A file that is no event, and a source of items that cannot be read, is noted with its reason and hides nothing else.
//!
//! The files are read before the write lock is taken. Of two runs that index one repository at once the later one may bring
//! older files; the files' times it notes are of what it read, so the next run sees the difference and reads the folder again.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use canon_model::envelope::RecordKind;
use canon_model::paths;
use canon_model::work_event::{RowState, WorkState};
use canon_model::{WorkContent, WorkEvent};
use canon_store::git_tier::{FileStamp, GitTier};
use rusqlite::{OptionalExtension as _, Transaction, params};

use super::compare::{DIRECTIVE, ItemRef};
use super::db::{Db, DbError};
use super::event::{Work, works};
use super::items::{Items, LeftOut};
use crate::brief_approve::sha256_hex;
use crate::cli_error::CliError;

/// How many folders are written in one transaction, so that other runs get their turn while a repository is read from nothing.
const FOLDERS_A_WRITE: usize = 500;

/// Whether the work of a row of `work` delivered, as the state of an item counts it: a building, documentation or fix that
/// ended with a result for its code or its text, which no other work took over.
pub(crate) const DELIVERED: &str = "work.state = 'closed' AND work.kind IN ('build', 'fix', 'documentation') AND EXISTS (SELECT 1 FROM result WHERE result.work = work.key AND result.row IN ('code', 'text') AND result.place <> 'passed_to')";

/// Why a repository could not be indexed. What the database held of it before is still there.
#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("the events of the works cannot be read: {0}")]
    Records(String),
    #[error("{0}")]
    Items(CliError),
}

impl From<rusqlite::Error> for IndexError {
    fn from(error: rusqlite::Error) -> Self {
        IndexError::Db(error.into())
    }
}

/// What a run read again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Indexed {
    /// The folders of works read again or taken away.
    pub folders: usize,
    /// Whether the items differed.
    pub items: bool,
}

/// The files of one folder below `kind=work_event/`.
#[derive(Debug, Default)]
struct Folder {
    /// The names, sizes and times of its files. Empty when a file is so young that a rewrite could keep them.
    stamp: String,
    /// Below the ledger's root.
    files: Vec<PathBuf>,
}

/// One folder and what its files say.
struct ReadFolder {
    name: String,
    stamp: String,
    works: BTreeMap<String, Work>,
    /// The ids of its private works.
    private: BTreeSet<String>,
    broken: Vec<(String, String)>,
}

/// Begins what is noted of a folder whose files cannot be told by their times: the digest of what they said follows.
const READ_AGAIN: &str = "?";

impl ReadFolder {
    /// What is noted of a folder that has to be read again next time.
    fn said(&self) -> Result<String, IndexError> {
        let works: Vec<(&String, &Vec<WorkEvent>)> = self
            .works
            .iter()
            .map(|(id, work)| (id, &work.events))
            .collect();
        let said = serde_json::to_vec(&(works, &self.private, &self.broken))
            .map_err(|error| IndexError::Records(error.to_string()))?;
        Ok(format!("{READ_AGAIN}{}", sha256_hex(&said)))
    }

    /// Whether it went after it was listed.
    fn is_gone(&self) -> bool {
        self.works.is_empty() && self.broken.is_empty()
    }
}

/// Brings what `db` holds of the repository `name`, whose folder is `repo`, up to date. The events of private works are read from
/// the folder `private`; without one only their states are known.
///
/// # Errors
/// The records or the settings cannot be read, or the database cannot be used.
pub fn index(
    db: &mut Db,
    name: &str,
    repo: &Path,
    private: Option<&Path>,
) -> Result<Indexed, IndexError> {
    let (items, left_out) = Items::read_apart(repo).map_err(IndexError::Items)?;
    index_with(db, name, repo, private, (&items, &left_out), None)
}

/// [`index`] with the items of the repository, which the caller has read, and the name of the state the server lets it read.
pub(crate) fn index_with(
    db: &mut Db,
    name: &str,
    repo: &Path,
    private: Option<&Path>,
    (items, left_out): (&Items, &[LeftOut]),
    state: Option<&str>,
) -> Result<Indexed, IndexError> {
    let digest = digest_of(items, left_out);
    // without the folder of the private works less is known of the same records
    let with = if private.is_some() { " private" } else { "" };
    let state = state.map(|state| format!("{state}{with}"));
    if let Some(state) = &state
        && holds(db, name, state, &digest)?
        && !(private.is_some() && misses_a_private_event(db, Some(name))?)
    {
        return Ok(Indexed::default());
    }
    let mut listed = folders(&repo.join(paths::LEDGER_DIR), RecordKind::WorkEvent)?;
    if private.is_some() {
        // what was read without the folder is read again with it
        for folder in listed.values_mut().filter(|held| !held.stamp.is_empty()) {
            folder.stamp.push_str(" private");
        }
    }
    let indexed = index_listed(db, name, repo, private, listed, (items, left_out))?;
    if let Some(state) = state {
        note_state_if_free(db, name, &state, &digest);
    }
    Ok(indexed)
}

/// Whether the database holds the repository `name` as it is in `state`, with the items of `digest`: a source that could not be
/// read for a moment leaves other items behind in the same state.
fn holds(db: &Db, name: &str, state: &str, digest: &str) -> rusqlite::Result<bool> {
    db.conn()
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM repository WHERE name = ?1 AND state = ?2 AND items = ?3)")?
        .query_row([name, state, digest], |row| row.get(0))
}

/// Takes the note of a state away from `repository`, in each transaction that writes what is read from its records.
pub(crate) fn forget_state(tx: &Transaction<'_>, repository: i64) -> rusqlite::Result<()> {
    tx.prepare_cached("UPDATE repository SET state = NULL WHERE id = ?1 AND state IS NOT NULL")?
        .execute([repository])?;
    Ok(())
}

/// Notes that the database holds the repository `name` as it is in `state`, unless a run at another commit wrote other items than
/// those with `digest` meanwhile. A favour to the runs after this one, as [`note_times_if_free`].
fn note_state_if_free(db: &Db, name: &str, state: &str, digest: &str) {
    let noted = db.write_if_free().and_then(|tx| {
        tx.execute(
            "UPDATE repository SET state = ?2 WHERE name = ?1 AND items = ?3",
            [name, state, digest],
        )?;
        tx.commit()
    });
    drop(noted);
}

/// Whether an event of a private work of the repository `name`, or of any, could not be read. It may come back, and nothing in
/// the records says so then.
pub(crate) fn misses_a_private_event(db: &Db, name: Option<&str>) -> rusqlite::Result<bool> {
    db.conn()
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM work JOIN repository ON repository.id = work.repository JOIN event ON event.work = work.key WHERE work.private AND (?1 IS NULL OR repository.name = ?1) AND json_extract(event.body, '$.event') = 'private')")?
        .query_row([name], |row| row.get(0))
}

/// [`index`] from the folders `listed` a moment ago. Other runs may have written and indexed since.
fn index_listed(
    db: &mut Db,
    name: &str,
    repo: &Path,
    private: Option<&Path>,
    mut listed: BTreeMap<String, Folder>,
    (items, left_out): (&Items, &[LeftOut]),
) -> Result<Indexed, IndexError> {
    let ledger = repo.join(paths::LEDGER_DIR);
    let tx = db.write()?;
    tx.execute(
        "INSERT INTO repository (name) VALUES (?1) ON CONFLICT DO NOTHING",
        [name],
    )?;
    let (repository, held_items, was_indexed): (i64, Option<String>, bool) = tx.query_row(
        "SELECT id, items, indexed FROM repository WHERE name = ?1",
        [name],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let held: HashMap<String, String> = tx
        .prepare("SELECT name, stamp FROM folder WHERE repository = ?1")?
        .query_map([repository], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut gone: Vec<&String> = held
        .keys()
        .filter(|folder| !listed.contains_key(*folder))
        .collect();
    if !gone.is_empty() {
        // one that is there now came after the listing, and the run that indexed it took its opening away
        let there = folders(&ledger, RecordKind::WorkEvent)?;
        gone.retain(|folder| !there.contains_key(*folder));
    }
    // what this run writes may be of another state, so nobody trusts the note until a run that names one ends
    forget_state(&tx, repository)?;
    for folder in &gone {
        super::note::of_folder(&tx, repository, name, folder)?;
        forget(&tx, repository, folder)?;
    }
    let digest = digest_of(items, left_out);
    let mut indexed = Indexed {
        folders: gone.len(),
        items: held_items.as_ref() != Some(&digest),
    };
    if indexed.items {
        write_items(&tx, repository, items, left_out)?;
        tx.execute(
            "UPDATE repository SET items = ?2, issue_source = ?3 WHERE id = ?1",
            params![repository, digest, items.has_issue_source()],
        )?;
    }
    tx.commit()?;

    listed.retain(|name, folder| folder.stamp.is_empty() || held.get(name) != Some(&folder.stamp));
    indexed.folders += listed.len();
    let tier = GitTier::new(ledger);
    let mut changed = listed.into_iter();
    let mut writes = indexed.items || !gone.is_empty();
    // folders that say what they said, and whose files are old enough now to be told by their times
    let mut settled: Vec<(String, String)> = Vec::new();
    loop {
        let read: Vec<ReadFolder> = changed
            .by_ref()
            .take(FOLDERS_A_WRITE)
            .map(|(name, folder)| read_folder(&tier, private, name, folder))
            .collect();
        if read.is_empty() {
            break;
        }
        let mut differ = Vec::with_capacity(read.len());
        for mut folder in read {
            let before = held.get(&folder.name);
            if folder.stamp.is_empty() || before.is_some_and(|held| held.starts_with(READ_AGAIN)) {
                let said = folder.said()?;
                if before == Some(&said) {
                    if !folder.stamp.is_empty() {
                        settled.push((folder.name, folder.stamp));
                    }
                    continue;
                }
                if folder.stamp.is_empty() {
                    folder.stamp = said;
                }
            }
            differ.push(folder);
        }
        if differ.is_empty() {
            continue;
        }
        writes = true;
        let tx = db.write()?;
        forget_state(&tx, repository)?;
        for folder in &differ {
            super::note::of_folder(&tx, repository, name, &folder.name)?;
            forget(&tx, repository, &folder.name)?;
            if !folder.is_gone() {
                write_folder(&tx, repository, name, folder)?;
                super::note::of_folder(&tx, repository, name, &folder.name)?;
            }
            if !folder.broken.is_empty() {
                // nothing says which works the file was of
                super::note::everything();
            }
        }
        tx.commit()?;
    }
    // noted also when the run writes nothing else: else a volume that was just filled, all of it young, is read whole each
    // time until somebody writes
    if !settled.is_empty() {
        if writes {
            note_times(db.write()?, repository, &settled)?;
        } else {
            note_times_if_free(db, repository, &settled);
        }
    }
    crate::directives::lines::index(db, repository, &tier)?;
    if !was_indexed {
        db.conn().execute(
            "UPDATE repository SET indexed = 1 WHERE id = ?1",
            [repository],
        )?;
    }
    Ok(indexed)
}

/// Notes the names, sizes and times of folders that say what they said, by which a later run leaves them unread.
fn note_times(
    tx: Transaction<'_>,
    repository: i64,
    settled: &[(String, String)],
) -> rusqlite::Result<()> {
    for (folder, stamp) in settled {
        tx.prepare_cached("UPDATE folder SET stamp = ?3 WHERE repository = ?1 AND name = ?2")?
            .execute(params![repository, folder, stamp])?;
    }
    tx.commit()
}

/// [`note_times`] for a run that writes nothing else: a favour to the runs after it, which it neither waits for nor fails
/// by. One of those notes what could not be noted now.
fn note_times_if_free(db: &Db, repository: i64, settled: &[(String, String)]) {
    if let Ok(tx) = db.write_if_free() {
        drop(note_times(tx, repository, settled));
    }
}

/// The files of a kind that has no folders.
pub(crate) struct ListedFiles {
    /// The names, sizes and times of the files. `None` when one is so young that a rewrite could keep them, or when there is none.
    pub(crate) stamp: Option<String>,
    /// Below the ledger's root.
    pub(crate) files: Vec<PathBuf>,
}

impl ListedFiles {
    pub(crate) fn of(ledger: &Path, kind: RecordKind) -> Result<ListedFiles, IndexError> {
        let folder = folders(ledger, kind)?.remove("").unwrap_or_default();
        Ok(ListedFiles {
            stamp: Some(folder.stamp).filter(|stamp| !stamp.is_empty()),
            files: folder.files,
        })
    }
}

/// The folders below `kind=<kind>/` of `ledger`, by name; a file that lies in none of them is under the empty name.
fn folders(ledger: &Path, kind: RecordKind) -> Result<BTreeMap<String, Folder>, IndexError> {
    let kind = PathBuf::from(format!("kind={}", kind.as_str()));
    let unlisted = |path: &Path, error: &std::io::Error| {
        IndexError::Records(format!("`{}`: {error}", path.display()))
    };
    let mut found: BTreeMap<String, Folder> = BTreeMap::new();
    let mut stamps: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
    let mut open = vec![(String::new(), kind)];
    while let Some((name, below)) = open.pop() {
        let entries = match canon_store::eio::read_dir(ledger.join(&below)) {
            Ok(entries) => entries,
            // no work yet, or a folder that went since it was listed
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(unlisted(&below, &error)),
        };
        let mut entries = entries
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| unlisted(&below, &error))?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = below.join(entry.file_name());
            // of a symbolic link, the link itself: the reader refuses it
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(unlisted(&path, &error)),
            };
            if metadata.is_dir() && name.is_empty() {
                open.push((entry.file_name().to_string_lossy().into_owned(), path));
                continue;
            }
            let stamp = stamps
                .entry(name.clone())
                .or_insert_with(|| Some(Vec::new()));
            let settled = FileStamp::of(&metadata).is_some();
            let time = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
            match (stamp.as_mut(), time.filter(|_| settled)) {
                (Some(stamp), Some(time)) => {
                    stamp.extend(entry.file_name().as_encoded_bytes());
                    stamp.push(0);
                    stamp.extend(metadata.len().to_le_bytes());
                    stamp.extend(time.as_nanos().to_le_bytes());
                }
                _ => *stamp = None,
            }
            found.entry(name.clone()).or_default().files.push(path);
        }
    }
    for (name, stamp) in stamps {
        if let (Some(folder), Some(stamp)) = (found.get_mut(&name), stamp) {
            folder.stamp = sha256_hex(&stamp);
        }
    }
    Ok(found)
}

fn read_folder(tier: &GitTier, private: Option<&Path>, name: String, folder: Folder) -> ReadFolder {
    let mut events: Vec<WorkEvent> = Vec::with_capacity(folder.files.len());
    let mut broken = Vec::new();
    let mut stamp = folder.stamp;
    let mut private_works = BTreeSet::new();
    let mut unread: BTreeMap<String, String> = BTreeMap::new();
    for file in folder.files {
        let read = match tier.read_at(RecordKind::WorkEvent, &file) {
            Ok(read) => read,
            Err(_) if is_gone(&tier.root().join(&file)) => {
                stamp.clear();
                continue;
            }
            Err(error) => {
                broken.push((shown(&file), error.to_string()));
                continue;
            }
        };
        broken.extend(
            read.violations
                .into_iter()
                .map(|violation| (shown(&file), violation.detail)),
        );
        for record in read.records {
            let event: WorkEvent = match serde_json::from_value(record.0) {
                Ok(event) => event,
                Err(error) => {
                    broken.push((shown(&file), error.to_string()));
                    continue;
                }
            };
            let WorkContent::Private { .. } = event.content else {
                events.push(event);
                continue;
            };
            private_works.insert(event.work_id.to_string());
            match private.map(|folder| super::private::read(folder, &event)) {
                Some(Ok(event)) => events.push(event),
                Some(Err(why)) => {
                    // the file may come back, and nothing in the records changes then
                    stamp.clear();
                    broken.push((shown(&file), why));
                    events.push(event);
                }
                None => {
                    unread.insert(event.work_id.to_string(), shown(&file));
                    events.push(event);
                }
            }
        }
    }
    let works = works(events);
    // one that ended is in nobody's way
    broken.extend(
        unread
            .into_iter()
            .filter(|(work, _)| {
                works
                    .get(work)
                    .is_some_and(|work| work.state() == WorkState::Open)
            })
            .map(|(_, file)| (file, "a private work: only its server reads it".to_string())),
    );
    ReadFolder {
        name,
        stamp,
        works,
        private: private_works,
        broken,
    }
}

fn is_gone(file: &Path) -> bool {
    std::fs::symlink_metadata(file).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

pub(crate) fn shown(file: &Path) -> String {
    format!("{}/{}", paths::LEDGER_DIR, file.display())
}

fn digest_of(items: &Items, left_out: &[LeftOut]) -> String {
    let mut held: Vec<u8> = Vec::new();
    let mut add = |text: &str| {
        held.extend(text.len().to_le_bytes());
        held.extend(text.as_bytes());
    };
    for item in &items.items {
        add(&item.id);
        add(&item.title);
        add(&item.above.join("\n"));
    }
    for source in left_out {
        add(&source.source);
        add(&source.error.to_string());
    }
    // a source `issues` with nothing in it says of no item that it is there, and is told apart all the same
    if items.has_issue_source() {
        add("issues");
    }
    sha256_hex(&held)
}

/// A count as the integer that stores it.
fn number(count: usize) -> rusqlite::Result<i64> {
    i64::try_from(count).map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}

fn write_items(
    tx: &Transaction<'_>,
    repository: i64,
    items: &Items,
    left_out: &[LeftOut],
) -> rusqlite::Result<()> {
    for table in ["item", "above", "left_out"] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE repository = ?1"),
            [repository],
        )?;
    }
    let mut item = tx.prepare("INSERT INTO item (repository, id, title) VALUES (?1, ?2, ?3)")?;
    let mut above = tx.prepare(
        "INSERT INTO above (repository, item, above) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
    )?;
    for held in &items.items {
        item.execute(params![repository, held.id, held.title])?;
        for up in &held.above {
            above.execute(params![repository, held.id, up])?;
        }
    }
    let mut out = tx.prepare(
        "INSERT INTO left_out (repository, source, reason) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
    )?;
    for source in left_out {
        out.execute(params![repository, source.source, source.error.to_string()])?;
    }
    Ok(())
}

/// Takes away a folder with everything its files said.
fn forget(tx: &Transaction<'_>, repository: i64, folder: &str) -> rusqlite::Result<()> {
    let key: Option<i64> = tx
        .prepare_cached("SELECT id FROM folder WHERE repository = ?1 AND name = ?2")?
        .query_row(params![repository, folder], |row| row.get(0))
        .optional()?;
    if let Some(key) = key {
        tx.prepare_cached(
            "DELETE FROM fts WHERE rowid IN (SELECT key FROM work WHERE folder = ?1)",
        )?
        .execute([key])?;
        tx.prepare_cached("DELETE FROM folder WHERE id = ?1")?
            .execute([key])?;
    }
    Ok(())
}

fn write_folder(
    tx: &Transaction<'_>,
    repository: i64,
    name: &str,
    folder: &ReadFolder,
) -> Result<(), DbError> {
    tx.prepare_cached("INSERT INTO folder (repository, name, stamp) VALUES (?1, ?2, ?3)")?
        .execute(params![repository, folder.name, folder.stamp])?;
    let key = tx.last_insert_rowid();
    for (path, reason) in &folder.broken {
        tx.prepare_cached("INSERT INTO broken (folder, path, reason) VALUES (?1, ?2, ?3)")?
            .execute(params![key, path, reason])?;
    }
    for (id, work) in &folder.works {
        let private = folder.private.contains(id);
        write_work(tx, repository, name, key, id, work, private)?;
        super::hold::read_from_records(tx, name, id, work)?;
        // the record is there, so nobody has to be told that the opening is on its way
        tx.prepare_cached("DELETE FROM opening WHERE repository = ?1 AND work = ?2")?
            .execute(params![name, id])?;
    }
    Ok(())
}

/// A row of the list of a work: as it was opened, and as the first closing that names it left it.
#[derive(Default)]
struct Row<'w> {
    version: Option<&'w str>,
    ended: Option<(RowState, Option<&'w str>)>,
}

fn write_work(
    tx: &Transaction<'_>,
    repository: i64,
    name: &str,
    folder: i64,
    id: &str,
    work: &Work,
    private: bool,
) -> rusqlite::Result<()> {
    let opening = work.opening();
    let title = work.title();
    let of_rows = work.repository_of_rows(name);
    let mut rows: BTreeMap<ItemRef, Row<'_>> = BTreeMap::new();
    for row in opening.into_iter().flat_map(|(_, opening)| &opening.list) {
        rows.entry(ItemRef::of_row(&row.id, of_rows))
            .or_insert(Row {
                version: row.version.as_deref(),
                ended: None,
            });
    }
    for row in work.closings().flat_map(|(_, closing)| &closing.rows) {
        rows.entry(ItemRef::of_row(&row.id, of_rows))
            .or_default()
            .ended
            .get_or_insert((row.state, row.proof.as_deref()));
    }
    tx.prepare_cached("INSERT INTO work (folder, repository, id, state, kind, title, opened_at, ended_at, moved_at, highest_hold, listed, private) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)")?
        .execute(params![
            folder,
            repository,
            id,
            work.state().as_str(),
            opening.map(|(_, opening)| opening.work_kind.as_str()),
            title,
            work.opened_at().map(|at| at.to_rfc3339()),
            work.end().map(|end| end.at.to_rfc3339()),
            work.moved_at().map(|at| at.to_rfc3339()),
            work.highest_hold(),
            number(rows.len())?,
            private,
        ])?;
    let key = tx.last_insert_rowid();
    if let Some(import) = work.import() {
        let mut former = tx.prepare_cached(
            "INSERT INTO former (repository, id, work) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        )?;
        for id in &import.former_ids {
            former.execute(params![repository, id, key])?;
        }
    }
    let mut event =
        tx.prepare_cached("INSERT INTO event (work, place, id, body) VALUES (?1, ?2, ?3, ?4)")?;
    for (place, held) in work.events.iter().enumerate() {
        let body = serde_json::to_string(held)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        event.execute(params![
            key,
            number(place)?,
            held.event_id.to_string(),
            body
        ])?;
    }
    let mut twice =
        tx.prepare_cached("INSERT INTO said_twice (work, place, what) VALUES (?1, ?2, ?3)")?;
    for (place, what) in work.said_twice().iter().enumerate() {
        twice.execute(params![key, number(place)?, what])?;
    }
    if let Some(repos) = work.for_repositories() {
        let mut work_for = tx.prepare_cached(
            "INSERT INTO work_for (work, repository) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
        )?;
        for repo_name in repos {
            work_for.execute(params![key, repo_name])?;
        }
    }
    if let Some((_, opening)) = opening {
        let mut target = tx.prepare_cached(
            "INSERT INTO target (work, repository, item) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        )?;
        for named in &opening.targets {
            let item = ItemRef::parse(named, name);
            target.execute(params![key, item.repository, item.item])?;
        }
        let mut deliverable = tx.prepare_cached(
            "INSERT INTO deliverable (work, row, performer) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        )?;
        for assignment in &opening.deliverables {
            if let Some(performer) = &assignment.performer {
                deliverable.execute(params![key, assignment.row.as_str(), performer])?;
            }
        }
    }
    let direct_milestones = work.direct_milestones();
    if !direct_milestones.is_empty() {
        let default_repo = crate::roadmap::membership::default_roadmap_repo(
            name,
            work.for_repositories().unwrap_or(&[]),
        );
        let mut work_milestone = tx.prepare_cached(
            "INSERT INTO work_milestone (work, repository, milestone) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        )?;
        for raw in direct_milestones {
            let (ms_repo, ms_id) =
                crate::roadmap::membership::parse_milestone_ref(raw, default_repo);
            if !ms_repo.is_empty() && !ms_id.is_empty() {
                work_milestone.execute(params![key, ms_repo, ms_id])?;
            }
        }
    }
    let mut directive = tx.prepare_cached(
        "INSERT INTO directive (work, number) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
    )?;
    let removed = work.removed_directives();
    let targets = opening
        .into_iter()
        .flat_map(|(_, opening)| &opening.targets);
    let targets = targets.filter(|target| !ItemRef::parse(target, name).is_item());
    let targets = targets
        .filter(|target| target.starts_with(DIRECTIVE))
        .map(|target| crate::directives::bare(target))
        .filter(|number| !removed.contains(number));
    for number in targets.chain(work.directives()) {
        directive.execute(params![key, number])?;
    }
    let mut row = tx.prepare_cached(
        "INSERT INTO row (work, repository, id, version, state, proof) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (id, Row { version, ended }) in rows {
        let state = ended.map(|(state, _)| state.as_str());
        let proof = ended.and_then(|(_, proof)| proof);
        row.execute(params![key, id.repository, id.item, version, state, proof])?;
    }
    let mut result = tx.prepare_cached("INSERT INTO result (work, event, row, place, value, current) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
    for (event, closing) in work.closings() {
        for held in &closing.results {
            let (place, value) = held.is.name_and_value();
            result.execute(params![
                key,
                event.event_id.to_string(),
                held.row.as_str(),
                place,
                value,
                closing.current
            ])?;
        }
    }
    let text = work.text();
    if title.is_some() || !text.is_empty() {
        tx.prepare_cached("INSERT INTO fts (rowid, title, body) VALUES (?1, ?2, ?3)")?
            .execute(params![key, title.unwrap_or_default(), text])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const REPOSITORY: &str = "acme/shop";

    fn open(repo: &Path, work: &str) {
        let event: WorkEvent = serde_json::from_value(json!({
            "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "actor": {"agent_id": "ada"}, "authority": "unapproved-policy",
            "event_id": "01M9ZZN98KG7C8RR2WP9J5VPK8", "work_id": work, "seq": 1,
            "event": "open", "work_kind": "fix", "title": "t", "targets": ["standing#tests"]
        }))
        .unwrap();
        canon_store::store::Store::new(repo, false)
            .persist(&event)
            .unwrap();
    }

    fn held(db: &Db) -> Vec<(String, String)> {
        db.conn()
            .prepare("SELECT id, state FROM work ORDER BY id")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn a_state_the_database_holds_is_not_read_again_until_a_run_without_one_or_of_another_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        std::fs::write(repo.join("canon.yaml"), "storage: { mode: local }\n").unwrap();
        let mut db = Db::open(&repo.join(paths::WORKS_DB_FILE)).unwrap();
        let is_open = |work: &str| (work.to_string(), WorkState::Open.as_str().to_string());
        let (items, none) = (Items::default(), Vec::new());
        let read = |db: &mut Db, state: Option<&str>| {
            index_with(db, REPOSITORY, repo, None, (&items, &none), state).unwrap();
            held(db)
        };
        open(repo, "w1");
        assert_eq!(read(&mut db, Some("one")), [is_open("w1")]);
        // the server says that nothing moved, so nobody looks
        open(repo, "w2");
        assert_eq!(read(&mut db, Some("one")), [is_open("w1")]);
        assert_eq!(read(&mut db, Some("two")), [is_open("w1"), is_open("w2")]);

        // whoever names no state may leave another one behind
        let folder = repo.join(paths::LEDGER_DIR).join("kind=work_event/work=w1");
        read(&mut db, None);
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(read(&mut db, Some("two")), [is_open("w2")]);

        // other items came in before the note was made
        let digest = digest_of(&items, &none);
        note_state_if_free(&db, REPOSITORY, "three", "of other items");
        assert!(!holds(&db, REPOSITORY, "three", &digest).unwrap());
        note_state_if_free(&db, REPOSITORY, "three", &digest);
        assert!(holds(&db, REPOSITORY, "three", &digest).unwrap());
        assert!(!holds(&db, REPOSITORY, "three", "of other items").unwrap());
    }

    #[test]
    fn a_work_another_run_indexed_after_the_listing_stays_and_one_that_went_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        std::fs::write(repo.join("canon.yaml"), "storage: { mode: local }\n").unwrap();
        let ledger = repo.join(paths::LEDGER_DIR);
        let mut db = Db::open(&repo.join(paths::WORKS_DB_FILE)).unwrap();
        let is_open = |work: &str| (work.to_string(), WorkState::Open.as_str().to_string());

        let (items, none) = (Items::default(), Vec::new());
        // this run lists, another one opens a work and indexes it, and this run goes on
        open(repo, "w1");
        let before = folders(&ledger, RecordKind::WorkEvent).unwrap();
        open(repo, "w2");
        index(&mut db, REPOSITORY, repo, None).unwrap();
        index_listed(&mut db, REPOSITORY, repo, None, before, (&items, &none)).unwrap();
        assert_eq!(held(&db), [is_open("w1"), is_open("w2")]);

        // the other order: the folder goes after it was listed, and is not read
        let before = folders(&ledger, RecordKind::WorkEvent).unwrap();
        std::fs::remove_dir_all(ledger.join("kind=work_event/work=w2")).unwrap();
        index_listed(&mut db, REPOSITORY, repo, None, before, (&items, &none)).unwrap();
        index(&mut db, REPOSITORY, repo, None).unwrap();
        assert_eq!(held(&db), [is_open("w1")]);

        let mut new = Db::open(&repo.join("new.db")).unwrap();
        let before = folders(&ledger, RecordKind::WorkEvent).unwrap();
        std::fs::remove_dir_all(ledger.join("kind=work_event/work=w1")).unwrap();
        index_listed(&mut new, REPOSITORY, repo, None, before, (&items, &none)).unwrap();
        assert!(held(&new).is_empty(), "{:?}", held(&new));
    }

    #[test]
    fn noting_the_times_of_a_folder_neither_waits_for_the_write_lock_nor_fails_by_it() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        std::fs::write(repo.join("canon.yaml"), "storage: { mode: local }\n").unwrap();
        open(repo, "w1");
        let path = repo.join(paths::WORKS_DB_FILE);
        let mut db = Db::open(&path).unwrap();
        // the file is young, so the folder is noted by what it says
        index(&mut db, REPOSITORY, repo, None).unwrap();
        let (repository, name): (i64, String) = db
            .conn()
            .query_row("SELECT repository, name FROM folder", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        let stamp = |db: &Db| -> String {
            db.conn()
                .query_row("SELECT stamp FROM folder", [], |row| row.get(0))
                .unwrap()
        };
        let waits = |db: &Db| -> i64 {
            db.conn()
                .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
                .unwrap()
        };
        let (said, waited) = (stamp(&db), waits(&db));
        let times = [(name, "the times".to_string())];

        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let asked = std::time::Instant::now();
        note_times_if_free(&db, repository, &times);
        assert!(asked.elapsed().as_secs() < 2, "{:?}", asked.elapsed());
        assert_eq!(stamp(&db), said);
        assert_eq!(
            waits(&db),
            waited,
            "what writes after it waits as it did before"
        );
        other.execute_batch("ROLLBACK").unwrap();

        note_times_if_free(&db, repository, &times);
        assert_eq!(stamp(&db), "the times");
    }
}
