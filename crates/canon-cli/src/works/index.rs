//! What the database of the works holds of one repository, read from its records and its code.
//!
//! # What is read again
//! A work has a folder of its own under `kind=work_event/`. The database remembers of each folder the names, sizes and times of
//! its files, so a run reads the folders that changed and no other. The items are read each time and written when they differ.
//!
//! # What does not read
//! A file that is no event, and a source of items that cannot be read, is noted with its reason and hides nothing else.
//!
//! The files are read before the write lock is taken. Of two runs that index one repository at once the later one may bring
//! older files; the files' times it notes are of what it read, so the next run sees the difference and reads the folder again.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use canon_model::envelope::RecordKind;
use canon_model::paths;
use canon_model::work_event::RowState;
use canon_model::WorkEvent;
use canon_store::git_tier::{FileStamp, GitTier};
use rusqlite::{params, OptionalExtension as _, Transaction};

use super::compare::ItemRef;
use super::db::{Db, DbError};
use super::event::{works, Work};
use super::items::{Items, LeftOut};
use crate::brief_approve::sha256_hex;
use crate::cli_error::CliError;

/// How many folders are written in one transaction, so that other runs get their turn while a repository is read from nothing.
const FOLDERS_A_WRITE: usize = 500;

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
    broken: Vec<(String, String)>,
}

/// Brings what `db` holds of the repository `name`, whose folder is `repo`, up to date.
///
/// # Errors
/// The records or the settings cannot be read, or the database cannot be used.
pub fn index(db: &mut Db, name: &str, repo: &Path) -> Result<Indexed, IndexError> {
    let (items, left_out) = Items::read_apart(repo).map_err(IndexError::Items)?;
    let ledger = repo.join(paths::LEDGER_DIR);
    let mut folders = folders(&ledger)?;

    let tx = db.write()?;
    tx.execute(
        "INSERT INTO repository (name) VALUES (?1) ON CONFLICT DO NOTHING",
        [name],
    )?;
    let (repository, held_items): (i64, Option<String>) = tx.query_row(
        "SELECT id, items FROM repository WHERE name = ?1",
        [name],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let held: HashMap<String, String> = tx
        .prepare("SELECT name, stamp FROM folder WHERE repository = ?1")?
        .query_map([repository], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let gone: Vec<&String> = held
        .keys()
        .filter(|folder| !folders.contains_key(*folder))
        .collect();
    for folder in &gone {
        forget(&tx, repository, folder)?;
    }
    let digest = digest_of(&items, &left_out);
    let mut indexed = Indexed {
        folders: gone.len(),
        items: held_items.as_ref() != Some(&digest),
    };
    if indexed.items {
        write_items(&tx, repository, &items, &left_out)?;
        tx.execute(
            "UPDATE repository SET items = ?2 WHERE id = ?1",
            params![repository, digest],
        )?;
    }
    tx.commit()?;

    folders.retain(|name, folder| folder.stamp.is_empty() || held.get(name) != Some(&folder.stamp));
    indexed.folders += folders.len();
    let tier = GitTier::new(ledger);
    let mut changed = folders.into_iter();
    loop {
        let read: Vec<ReadFolder> = changed
            .by_ref()
            .take(FOLDERS_A_WRITE)
            .map(|(name, folder)| read_folder(&tier, name, folder))
            .collect();
        if read.is_empty() {
            break;
        }
        let tx = db.write()?;
        for folder in &read {
            forget(&tx, repository, &folder.name)?;
            write_folder(&tx, repository, name, folder)?;
        }
        tx.commit()?;
    }
    db.conn().execute(
        "UPDATE repository SET indexed = 1 WHERE id = ?1 AND indexed = 0",
        [repository],
    )?;
    Ok(indexed)
}

/// The folders below `kind=work_event/` of `ledger`, by name; a file that lies in none of them is under the empty name.
fn folders(ledger: &Path) -> Result<BTreeMap<String, Folder>, IndexError> {
    let kind = PathBuf::from(format!("kind={}", RecordKind::WorkEvent.as_str()));
    let unlisted = |path: &Path, error: &std::io::Error| {
        IndexError::Records(format!("`{}`: {error}", path.display()))
    };
    let mut found: BTreeMap<String, Folder> = BTreeMap::new();
    let mut stamps: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
    let mut open = vec![(String::new(), kind)];
    while let Some((name, below)) = open.pop() {
        let entries = match canon_store::eio::read_dir(ledger.join(&below)) {
            Ok(entries) => entries,
            Err(error) if name.is_empty() && error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(found)
            }
            Err(error) => return Err(unlisted(&below, &error)),
        };
        let mut entries = entries
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| unlisted(&below, &error))?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = below.join(entry.file_name());
            // of a symbolic link, the link itself: the reader refuses it
            let metadata = entry.metadata().map_err(|error| unlisted(&path, &error))?;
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

fn read_folder(tier: &GitTier, name: String, folder: Folder) -> ReadFolder {
    let mut events: Vec<WorkEvent> = Vec::with_capacity(folder.files.len());
    let mut broken = Vec::new();
    for file in folder.files {
        let read = match tier.read_at(RecordKind::WorkEvent, &file) {
            Ok(read) => read,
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
            match serde_json::from_value(record.0) {
                Ok(event) => events.push(event),
                Err(error) => broken.push((shown(&file), error.to_string())),
            }
        }
    }
    ReadFolder {
        name,
        stamp: folder.stamp,
        works: works(events),
        broken,
    }
}

fn shown(file: &Path) -> String {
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
) -> rusqlite::Result<()> {
    tx.prepare_cached("INSERT INTO folder (repository, name, stamp) VALUES (?1, ?2, ?3)")?
        .execute(params![repository, folder.name, folder.stamp])?;
    let key = tx.last_insert_rowid();
    for (path, reason) in &folder.broken {
        tx.prepare_cached("INSERT INTO broken (folder, path, reason) VALUES (?1, ?2, ?3)")?
            .execute(params![key, path, reason])?;
    }
    for (id, work) in &folder.works {
        write_work(tx, repository, name, key, id, work)?;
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
) -> rusqlite::Result<()> {
    let opening = work.opening();
    let title = opening.map(|(_, opening)| opening.title.as_str());
    let mut rows: BTreeMap<ItemRef, Row<'_>> = BTreeMap::new();
    for row in opening.into_iter().flat_map(|(_, opening)| &opening.list) {
        rows.entry(ItemRef::of_row(&row.id, name)).or_insert(Row {
            version: row.version.as_deref(),
            ended: None,
        });
    }
    for row in work.closings().flat_map(|(_, closing)| &closing.rows) {
        rows.entry(ItemRef::of_row(&row.id, name))
            .or_default()
            .ended
            .get_or_insert((row.state, row.proof.as_deref()));
    }
    tx.prepare_cached("INSERT INTO work (folder, repository, id, state, kind, title, opened_at, ended_at, highest_hold, listed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)")?
        .execute(params![
            folder,
            repository,
            id,
            work.state().as_str(),
            opening.map(|(_, opening)| opening.work_kind.as_str()),
            title,
            opening.map(|(event, _)| event.envelope.at.to_rfc3339()),
            work.end().map(|event| event.envelope.at.to_rfc3339()),
            work.highest_hold(),
            number(rows.len())?,
        ])?;
    let key = tx.last_insert_rowid();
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
