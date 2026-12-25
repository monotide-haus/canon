//! The database of the works: one SQLite file for all repositories of a server, or [`paths::WORKS_DB_FILE`] of a repository
//! without one.
//!
//! # The records win
//! What [`super::index`] writes ([`DERIVED`]) is read from the records and the code and from nothing else, so a file that is
//! gone is built again and says the same. A run that records an event never writes the event here. The openings on their way
//! ([`KEPT`]) are the exception: no record holds them.
//!
//! A canon that reads other derived tables drops them and builds its own; the kept ones stay.

use std::path::Path;
use std::time::{Duration, Instant};

use canon_model::paths;
use rusqlite::{Connection, OptionalExtension as _, Transaction, TransactionBehavior};

/// How long a run waits for another one that writes.
const BUSY: Duration = Duration::from_secs(5);

/// The tables read from the records and the code. `repository.indexed` says that a repository was read to its end once.
const DERIVED: &str = "
CREATE TABLE repository (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, items TEXT, indexed INTEGER NOT NULL DEFAULT 0);
CREATE TABLE left_out (repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, source TEXT NOT NULL, reason TEXT NOT NULL, PRIMARY KEY (repository, source)) WITHOUT ROWID;
CREATE TABLE item (repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, id TEXT NOT NULL, title TEXT NOT NULL, PRIMARY KEY (repository, id)) WITHOUT ROWID;
CREATE TABLE above (repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, item TEXT NOT NULL, above TEXT NOT NULL, PRIMARY KEY (repository, item, above)) WITHOUT ROWID;
CREATE INDEX above_up ON above (repository, above);
CREATE TABLE folder (id INTEGER PRIMARY KEY, repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, name TEXT NOT NULL, stamp TEXT NOT NULL, UNIQUE (repository, name));
CREATE TABLE broken (folder INTEGER NOT NULL REFERENCES folder ON DELETE CASCADE, path TEXT NOT NULL, reason TEXT NOT NULL);
CREATE INDEX broken_folder ON broken (folder);
CREATE TABLE work (key INTEGER PRIMARY KEY, folder INTEGER NOT NULL REFERENCES folder ON DELETE CASCADE, repository INTEGER NOT NULL, id TEXT NOT NULL, state TEXT NOT NULL, kind TEXT, title TEXT, opened_at TEXT, ended_at TEXT, highest_hold INTEGER NOT NULL, listed INTEGER NOT NULL);
CREATE INDEX work_id ON work (repository, id);
CREATE INDEX work_folder ON work (folder);
CREATE TABLE event (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, place INTEGER NOT NULL, id TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (work, place)) WITHOUT ROWID;
CREATE TABLE said_twice (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, place INTEGER NOT NULL, what TEXT NOT NULL, PRIMARY KEY (work, place)) WITHOUT ROWID;
CREATE TABLE target (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, repository TEXT NOT NULL, item TEXT NOT NULL, PRIMARY KEY (work, repository, item)) WITHOUT ROWID;
CREATE INDEX target_item ON target (repository, item);
CREATE TABLE row (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, repository TEXT NOT NULL, id TEXT NOT NULL, version TEXT, state TEXT, proof TEXT, PRIMARY KEY (work, repository, id)) WITHOUT ROWID;
CREATE INDEX row_id ON row (repository, id);
CREATE TABLE deliverable (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, row TEXT NOT NULL, performer TEXT NOT NULL, PRIMARY KEY (work, row, performer)) WITHOUT ROWID;
CREATE TABLE result (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, event TEXT NOT NULL, row TEXT NOT NULL, place TEXT NOT NULL, value TEXT NOT NULL, current INTEGER NOT NULL);
CREATE INDEX result_work ON result (work);
CREATE VIRTUAL TABLE fts USING fts5(title, body, tokenize='trigram');
";

/// The tables no record can bring back.
const KEPT: &str = "
CREATE TABLE IF NOT EXISTS opening (repository TEXT NOT NULL, work TEXT NOT NULL, at INTEGER NOT NULL, targets TEXT NOT NULL, list TEXT NOT NULL, PRIMARY KEY (repository, work)) WITHOUT ROWID;
";

/// Why the database could not be used.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("the database of the works is in use by another run for more than {} s", BUSY.as_secs())]
    Busy,
    #[error("the database of the works failed: {0}")]
    Sql(rusqlite::Error),
    #[error("the file of the works database cannot be made: {0}")]
    File(std::io::Error),
}

impl From<rusqlite::Error> for DbError {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
                DbError::Busy
            }
            _ => DbError::Sql(error),
        }
    }
}

/// The open database.
#[derive(Debug)]
pub struct Db {
    conn: Connection,
}

impl Db {
    /// The database of the repository at `repo`, which no server keeps.
    pub fn of_repository(repo: &Path) -> Result<Db, DbError> {
        Db::open(&repo.join(paths::WORKS_DB_FILE))
    }

    /// Opens the file at `path` and makes it, for its owner alone, when it is missing.
    pub fn open(path: &Path) -> Result<Db, DbError> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(DbError::File)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path).map_err(DbError::File)?;
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(BUSY)?;
        write_ahead(&conn)?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        if held_schema(&conn)?.as_deref() != Some(DERIVED) {
            make_tables(&mut conn)?;
        }
        Ok(Db { conn })
    }

    /// A transaction that holds the write lock from its first statement, so what it reads stays true until it commits.
    pub fn write(&mut self) -> Result<Transaction<'_>, DbError> {
        Ok(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}

/// Sets the write-ahead log. SQLite does not wait for another connection that sets it at the same time, so this does.
fn write_ahead(conn: &Connection) -> Result<(), DbError> {
    let since = Instant::now();
    loop {
        let set = conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
        match set.map_err(DbError::from) {
            Err(DbError::Busy) if since.elapsed() < BUSY => {
                std::thread::sleep(Duration::from_millis(20));
            }
            done => return done,
        }
    }
}

/// The derived tables the file holds, as the text that made them; none in a new file.
fn held_schema(conn: &Connection) -> Result<Option<String>, DbError> {
    let made: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'schema')",
        [],
        |row| row.get(0),
    )?;
    if !made {
        return Ok(None);
    }
    Ok(conn
        .query_row("SELECT derived FROM schema", [], |row| row.get(0))
        .optional()?)
}

fn make_tables(conn: &mut Connection) -> Result<(), DbError> {
    // a table that others refer to is dropped too, so the references are not looked at meanwhile
    conn.pragma_update(None, "foreign_keys", false)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // another run may have made them since they were looked for
    if held_schema(&tx)?.as_deref() != Some(DERIVED) {
        let old: Vec<String> = tx
            .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT IN ('opening') AND name NOT LIKE 'fts\\_%' ESCAPE '\\' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for table in old {
            tx.execute_batch(&format!("DROP TABLE \"{table}\""))?;
        }
        tx.execute_batch(DERIVED)?;
        tx.execute_batch(KEPT)?;
        tx.execute_batch("CREATE TABLE schema (derived TEXT NOT NULL)")?;
        tx.execute("INSERT INTO schema (derived) VALUES (?1)", [DERIVED])?;
    }
    tx.commit()?;
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_other_derived_tables_gets_new_ones_and_keeps_the_openings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("works.db");
        let db = Db::open(&path).unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO repository (name) VALUES ('a/b');
                 INSERT INTO opening VALUES ('a/b', 'w1', 1, '[]', '[]');
                 UPDATE schema SET derived = 'an older canon wrote other tables';",
            )
            .unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        let count = |table: &str| -> i64 {
            db.conn()
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap()
        };
        assert_eq!((count("repository"), count("opening")), (0, 1));
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_may_read_the_file() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("works.db");
        let _db = Db::open(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
