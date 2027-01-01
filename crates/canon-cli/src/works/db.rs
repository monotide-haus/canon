//! The database of the works: one SQLite file for all repositories of a server, or [`paths::WORKS_DB_FILE`] of a repository
//! without one.
//!
//! # The records win
//! What [`super::index`] writes ([`DERIVED`]) is read from the records and the code and from nothing else, so a file that is
//! gone is built again and says the same. A run that records an event never writes the event here. What no
//! record holds is the exception ([`KEPT`]): the openings on their way, who claimed a work, the drafts, what a session has not
//! been told yet, what a key was used for, and the merges a server was told of.
//!
//! # A copy until there is something to keep
//! In a repository without a server a run works on a copy of the file in memory ([`Db::copy_of_repository`]), so a read and a
//! refused call leave no trace. A run that keeps something goes on with the file ([`super::place::Place::settle`]).
//!
//! Another version of canon drops the derived tables and builds its own, since it may read what this one could not; the kept
//! ones stay.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use canon_model::paths;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags, OptionalExtension as _, Transaction, TransactionBehavior};

/// How long a run waits for another one that writes.
const BUSY: Duration = Duration::from_secs(5);

/// The tables read from the records and the code. `repository.indexed` says that a repository was read to its end once,
/// `repository.state` which state of its records and its code all of them say ([`super::index`]), and
/// `repository.directive_lines` which files its lines about directives were read from. `settled` holds, of the items those lines
/// name, what the files of their repository say ([`crate::directives::note`]), and `repository.settled_unsure` why none of that
/// is sure.
const DERIVED: &str = "
CREATE TABLE repository (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, items TEXT, issue_source INTEGER NOT NULL DEFAULT 0, directive_lines TEXT, settled_unsure TEXT, indexed INTEGER NOT NULL DEFAULT 0, state TEXT);
CREATE TABLE left_out (repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, source TEXT NOT NULL, reason TEXT NOT NULL, PRIMARY KEY (repository, source)) WITHOUT ROWID;
CREATE TABLE item (repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, id TEXT NOT NULL, title TEXT NOT NULL, PRIMARY KEY (repository, id)) WITHOUT ROWID;
CREATE TABLE above (repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, item TEXT NOT NULL, above TEXT NOT NULL, PRIMARY KEY (repository, item, above)) WITHOUT ROWID;
CREATE INDEX above_up ON above (repository, above);
CREATE TABLE folder (id INTEGER PRIMARY KEY, repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, name TEXT NOT NULL, stamp TEXT NOT NULL, UNIQUE (repository, name));
CREATE TABLE broken (folder INTEGER NOT NULL REFERENCES folder ON DELETE CASCADE, path TEXT NOT NULL, reason TEXT NOT NULL);
CREATE INDEX broken_folder ON broken (folder);
CREATE TABLE work (key INTEGER PRIMARY KEY, folder INTEGER NOT NULL REFERENCES folder ON DELETE CASCADE, repository INTEGER NOT NULL, id TEXT NOT NULL, state TEXT NOT NULL, kind TEXT, title TEXT, opened_at TEXT, ended_at TEXT, moved_at TEXT, highest_hold INTEGER NOT NULL, listed INTEGER NOT NULL, private INTEGER NOT NULL);
CREATE INDEX work_id ON work (repository, id);
CREATE INDEX work_folder ON work (folder);
CREATE TABLE former (repository INTEGER NOT NULL, id TEXT NOT NULL, work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, PRIMARY KEY (repository, id, work)) WITHOUT ROWID;
CREATE INDEX former_work ON former (work);
CREATE TABLE event (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, place INTEGER NOT NULL, id TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (work, place)) WITHOUT ROWID;
CREATE TABLE said_twice (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, place INTEGER NOT NULL, what TEXT NOT NULL, PRIMARY KEY (work, place)) WITHOUT ROWID;
CREATE TABLE target (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, repository TEXT NOT NULL, item TEXT NOT NULL, PRIMARY KEY (work, repository, item)) WITHOUT ROWID;
CREATE INDEX target_item ON target (repository, item);
CREATE TABLE work_for (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, repository TEXT NOT NULL, PRIMARY KEY (work, repository)) WITHOUT ROWID;
CREATE INDEX work_for_repo ON work_for (repository);
CREATE TABLE work_milestone (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, repository TEXT NOT NULL, milestone TEXT NOT NULL, PRIMARY KEY (work, repository, milestone)) WITHOUT ROWID;
CREATE INDEX work_milestone_repo ON work_milestone (repository, milestone);
CREATE TABLE row (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, repository TEXT NOT NULL, id TEXT NOT NULL, version TEXT, state TEXT, proof TEXT, PRIMARY KEY (work, repository, id)) WITHOUT ROWID;
CREATE INDEX row_id ON row (repository, id);
CREATE TABLE deliverable (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, row TEXT NOT NULL, performer TEXT NOT NULL, PRIMARY KEY (work, row, performer)) WITHOUT ROWID;
CREATE TABLE result (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, event TEXT NOT NULL, row TEXT NOT NULL, place TEXT NOT NULL, value TEXT NOT NULL, current INTEGER NOT NULL);
CREATE INDEX result_work ON result (work);
CREATE TABLE directive (work INTEGER NOT NULL REFERENCES work ON DELETE CASCADE, number TEXT NOT NULL, PRIMARY KEY (work, number)) WITHOUT ROWID;
CREATE TABLE directive_line (repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, id TEXT NOT NULL, event TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (repository, id)) WITHOUT ROWID;
CREATE TABLE directive_broken (repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, path TEXT NOT NULL, reason TEXT NOT NULL, PRIMARY KEY (repository, path)) WITHOUT ROWID;
CREATE TABLE settled (repository INTEGER NOT NULL REFERENCES repository ON DELETE CASCADE, item TEXT NOT NULL, noted TEXT NOT NULL, PRIMARY KEY (repository, item)) WITHOUT ROWID;
CREATE TABLE roadmap (repository INTEGER PRIMARY KEY REFERENCES repository ON DELETE CASCADE, noted TEXT NOT NULL);
CREATE VIRTUAL TABLE fts USING fts5(title, body, tokenize='trigram');
";

/// The tables no record can bring back whole. An opening and a hand-over say who holds a work, so a hold comes back as far as
/// they do ([`super::hold::read_from_records`]).
const KEPT: &str = "
CREATE TABLE IF NOT EXISTS opening (repository TEXT NOT NULL, work TEXT NOT NULL, at INTEGER NOT NULL, targets TEXT NOT NULL, list TEXT NOT NULL, PRIMARY KEY (repository, work)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS hold (repository TEXT NOT NULL, work TEXT NOT NULL, number INTEGER NOT NULL, actor TEXT NOT NULL, session TEXT NOT NULL, since TEXT NOT NULL, seen INTEGER NOT NULL, ended TEXT, ended_at TEXT, note TEXT, shifts INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (repository, work)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS hold_session ON hold (actor, session);
CREATE TABLE IF NOT EXISTS draft (repository TEXT NOT NULL, work TEXT NOT NULL, number INTEGER NOT NULL, actor TEXT NOT NULL, session TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL, states TEXT NOT NULL, PRIMARY KEY (repository, work, number)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS notice (id INTEGER PRIMARY KEY, actor TEXT NOT NULL, session TEXT NOT NULL, said TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS notice_session ON notice (actor, session);
CREATE TABLE IF NOT EXISTS heard (repository TEXT NOT NULL, work TEXT NOT NULL, actor TEXT NOT NULL, session TEXT NOT NULL, item TEXT NOT NULL, line TEXT NOT NULL, PRIMARY KEY (repository, work, actor, session, item, line)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS pending (repository TEXT NOT NULL, work TEXT NOT NULL, item TEXT NOT NULL, line TEXT NOT NULL, about TEXT NOT NULL, said TEXT NOT NULL, PRIMARY KEY (repository, work, item, line)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS request (repository TEXT NOT NULL, key TEXT NOT NULL, digest TEXT NOT NULL, PRIMARY KEY (repository, key)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS merged_pull (repository TEXT NOT NULL, number INTEGER NOT NULL, rev TEXT NOT NULL, branch TEXT, heard_at TEXT NOT NULL, changes TEXT NOT NULL, PRIMARY KEY (repository, number)) WITHOUT ROWID;
";

/// What a file has to say of itself to be taken as it is: this version of canon made its tables, in this schema of the
/// database. Two builds of one version can differ in [`KEPT`], which the derived text does not show: the number is raised
/// with every change of it.
const MADE_BY: &str = concat!("canon ", env!("CARGO_PKG_VERSION"), ", schema 6");

/// Why the database could not be used.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("the database of the works is in use by another run for more than {} s", BUSY.as_secs())]
    Busy,
    #[error("the database of the works failed: {0}")]
    Sql(rusqlite::Error),
    #[error("the file of the works database cannot be made: {0}")]
    File(std::io::Error),
    #[error("`{}` is damaged or no database. Delete it: the records bring back every work. Openings on their way, who holds a work, the drafts saved in it and the merges it was told of are lost with it", .0.display())]
    Damaged(PathBuf),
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
    /// Forgets everything of the repository `name`, also what no record can bring back.
    pub(crate) fn forget(&mut self, name: &str) -> Result<(), DbError> {
        let tx = self.write()?;
        // no cascade reaches the text index
        tx.execute(
            "DELETE FROM fts WHERE rowid IN (SELECT work.key FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1)",
            [name],
        )?;
        tx.execute("DELETE FROM repository WHERE name = ?1", [name])?;
        for kept in [
            "opening",
            "hold",
            "draft",
            "request",
            "heard",
            "pending",
            "merged_pull",
        ] {
            tx.execute(&format!("DELETE FROM {kept} WHERE repository = ?1"), [name])?;
        }
        tx.commit()?;
        super::note::everything();
        Ok(())
    }

    /// The database of the repository at `repo`, which no server keeps and which is called `name` now. All it holds is of that
    /// repository, so what is kept follows it when its `origin` gives it another name.
    pub fn of_repository(repo: &Path, name: &str) -> Result<Db, DbError> {
        Db::open(&repo.join(paths::WORKS_DB_FILE))?.now_called(name)
    }

    /// [`Self::of_repository`] as a copy in memory, which is gone with the run. A file that is missing is not made.
    pub fn copy_of_repository(repo: &Path, name: &str) -> Result<Db, DbError> {
        let path = repo.join(paths::WORKS_DB_FILE);
        named(&path, Db::copy(&path))?.now_called(name)
    }

    fn copy(path: &Path) -> Result<Db, DbError> {
        let mut copy = Connection::open_in_memory()?;
        if path.exists() {
            let file = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            file.busy_timeout(BUSY)?;
            let since = Instant::now();
            let backup = Backup::new(&file, &mut copy)?;
            while backup.step(-1)? != StepResult::Done {
                if since.elapsed() > BUSY {
                    return Err(DbError::Busy);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Db::with_tables(copy)
    }

    fn now_called(mut self, name: &str) -> Result<Db, DbError> {
        let renamed: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM repository WHERE name <> ?1)",
            [name],
            |row| row.get(0),
        )?;
        if renamed {
            let tx = self.write()?;
            for table in [
                "opening",
                "hold",
                "draft",
                "request",
                "heard",
                "pending",
                "merged_pull",
            ] {
                tx.execute(
                    &format!(
                        "UPDATE OR REPLACE {table} SET repository = ?1 WHERE repository <> ?1"
                    ),
                    [name],
                )?;
            }
            // what was read from the records is read again under the new name
            tx.execute("DELETE FROM fts", [])?;
            tx.execute("DELETE FROM repository", [])?;
            tx.commit()?;
        }
        Ok(self)
    }

    /// Opens the file at `path` and makes it, for its owner alone, when it is missing.
    pub fn open(path: &Path) -> Result<Db, DbError> {
        named(path, Db::open_file(path))
    }

    fn open_file(path: &Path) -> Result<Db, DbError> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(DbError::File)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path).map_err(DbError::File)?;
        let conn = Connection::open(path)?;
        conn.busy_timeout(BUSY)?;
        write_ahead(&conn)?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Db::with_tables(conn)
    }

    fn with_tables(mut conn: Connection) -> Result<Db, DbError> {
        conn.pragma_update(None, "foreign_keys", true)?;
        if !is_ours(held_schema(&conn)?.as_ref()) {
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

    /// [`Self::write`] only when nobody holds the write lock at this moment, for what a later run can write as well.
    pub(crate) fn write_if_free(&self) -> rusqlite::Result<Transaction<'_>> {
        self.conn.busy_timeout(Duration::ZERO)?;
        let taken = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate);
        self.conn.busy_timeout(BUSY)?;
        taken
    }

    /// [`Self::write`] for a run that asks its questions through [`Self::conn`]: what they say stays true until it commits.
    pub fn write_as_read(&self) -> Result<Transaction<'_>, DbError> {
        Ok(Transaction::new_unchecked(
            &self.conn,
            TransactionBehavior::Immediate,
        )?)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}

/// What came of using the file at `path`; one that is no database is named.
fn named(path: &Path, used: Result<Db, DbError>) -> Result<Db, DbError> {
    used.map_err(|error| match error {
        DbError::Sql(cause)
            if matches!(
                cause.sqlite_error_code(),
                Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
            ) =>
        {
            DbError::Damaged(path.to_path_buf())
        }
        other => other,
    })
}

/// Holds the database at one moment for what `conn` reads until the answer is dropped: a write about a work gives its row
/// another key, so a key that was read is of no use after it. Within a transaction that moment is held already.
pub(crate) fn one_moment(conn: &Connection) -> Result<Option<Transaction<'_>>, DbError> {
    if !conn.is_autocommit() {
        return Ok(None);
    }
    let held = Transaction::new_unchecked(conn, TransactionBehavior::Deferred)?;
    Ok(Some(held))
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

/// The canon that made the derived tables a file holds, and the text that made them.
struct HeldSchema {
    made_by: String,
    derived: String,
}

fn is_ours(held: Option<&HeldSchema>) -> bool {
    held.is_some_and(|held| held.made_by == MADE_BY && held.derived == DERIVED)
}

/// None in a new file.
fn held_schema(conn: &Connection) -> Result<Option<HeldSchema>, DbError> {
    let made: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'schema')",
        [],
        |row| row.get(0),
    )?;
    if !made {
        return Ok(None);
    }
    Ok(conn
        .query_row("SELECT made_by, derived FROM schema", [], |row| {
            Ok(HeldSchema {
                made_by: row.get(0)?,
                derived: row.get(1)?,
            })
        })
        .optional()?)
}

fn make_tables(conn: &mut Connection) -> Result<(), DbError> {
    // a table that others refer to is dropped too, so the references are not looked at meanwhile
    conn.pragma_update(None, "foreign_keys", false)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // another run may have made them since they were looked for
    let held = held_schema(&tx)?;
    if !is_ours(held.as_ref()) {
        // only what its maker derived: a table this canon does not know may be one of those no record brings back
        let old = held.as_ref().map_or("", |held| &held.derived);
        for table in old.lines().filter_map(table_made_by) {
            tx.execute_batch(&format!("DROP TABLE IF EXISTS \"{table}\""))?;
        }
        tx.execute_batch(DERIVED)?;
        tx.execute_batch(KEPT)?;
        // the holds of canon 0.64 stay, without what it did not note
        let is_noted = tx
            .prepare("SELECT 1 FROM pragma_table_info('hold') WHERE name = 'shifts'")?
            .exists([])?;
        if !is_noted {
            tx.execute_batch("ALTER TABLE hold ADD COLUMN ended_at TEXT; ALTER TABLE hold ADD COLUMN note TEXT; ALTER TABLE hold ADD COLUMN shifts INTEGER NOT NULL DEFAULT 0;")?;
        }
        // canon 0.64 says of no hold when it ended, also in a table that has the column
        tx.execute_batch(
            "UPDATE hold SET ended_at = since WHERE ended IS NOT NULL AND ended_at IS NULL",
        )?;
        tx.execute_batch("DROP TABLE IF EXISTS schema; CREATE TABLE schema (made_by TEXT NOT NULL, derived TEXT NOT NULL);")?;
        tx.execute(
            "INSERT INTO schema (made_by, derived) VALUES (?1, ?2)",
            [MADE_BY, DERIVED],
        )?;
    }
    tx.commit()?;
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(())
}

/// The table that a line of the text of a schema makes.
fn table_made_by(line: &str) -> Option<&str> {
    line.strip_prefix("CREATE TABLE ")
        .or_else(|| line.strip_prefix("CREATE VIRTUAL TABLE "))?
        .split(' ')
        .next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_version_of_canon_reads_everything_again_and_keeps_what_no_record_holds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("works.db");
        let db = Db::open(&path).unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO repository (name) VALUES ('a/b');
                 INSERT INTO opening VALUES ('a/b', 'w1', 1, '[]', '[]');
                 CREATE TABLE later (held TEXT);
                 CREATE TABLE shape (old TEXT);
                 UPDATE schema SET made_by = 'canon 0.0.1', derived = derived || 'CREATE TABLE shape (old TEXT);';",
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
        assert_eq!(count("later"), 0, "a table it does not know stays");
        db.conn().prepare("SELECT * FROM shape").unwrap_err();
    }

    #[test]
    fn the_holds_of_a_canon_that_noted_less_stay() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("works.db");
        let db = Db::open(&path).unwrap();
        db.conn()
            .execute_batch(
                "DROP TABLE hold;
                 CREATE TABLE hold (repository TEXT NOT NULL, work TEXT NOT NULL, number INTEGER NOT NULL, actor TEXT NOT NULL, session TEXT NOT NULL, since TEXT NOT NULL, seen INTEGER NOT NULL, ended TEXT, PRIMARY KEY (repository, work)) WITHOUT ROWID;
                 INSERT INTO hold VALUES ('a/b', 'w1', 3, 'ada', 's-1', '2026-12-25T10:00:00Z', 5, NULL), ('a/b', 'w2', 4, 'bo', 's-2', '2026-12-25T11:00:00Z', 6, 'was let go');
                 DROP TABLE former;
                 UPDATE schema SET made_by = 'canon 0.64.0', derived = replace(derived, 'CREATE TABLE former ', '');",
            )
            .unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        let read = |work: &str| {
            super::super::hold::read(db.conn(), "a/b", work)
                .unwrap()
                .unwrap()
        };
        assert_eq!((read("w1").number, read("w1").ended), (3, None));
        assert_eq!(read("w2").ended.unwrap().text(), "was let go");
    }

    /// Canon 0.64 takes the table as this version left it, and ends a hold without saying when.
    #[test]
    fn a_hold_that_ended_while_canon_0_64_ran_in_between_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("works.db");
        let db = Db::open(&path).unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO hold VALUES ('a/b', 'w1', 3, 'ada', 's-1', '2026-12-25T10:00:00Z', 5, NULL, NULL, NULL, 2), ('a/b', 'w2', 4, 'bo', 's-2', '2026-12-25T11:00:00Z', 6, 'was let go', '2026-12-25T12:00:00Z', 'the rest is easy', 1);
                 UPDATE hold SET ended = 'was let go' WHERE work = 'w1';
                 INSERT OR REPLACE INTO hold (repository, work, number, actor, session, since, seen, ended) VALUES ('a/b', 'w3', 1, 'cy', 's-3', '2026-12-25T13:00:00Z', 7, 'was handed to bo');
                 DROP TABLE former;
                 UPDATE schema SET made_by = 'canon 0.64.0', derived = replace(derived, 'CREATE TABLE former ', '');",
            )
            .unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        let ended = |work: &str| {
            let hold = super::super::hold::read(db.conn(), "a/b", work);
            hold.unwrap().unwrap().ended.unwrap()
        };
        assert_eq!(ended("w1").at, "2026-12-25T10:00:00Z");
        assert_eq!(ended("w3").at, "2026-12-25T13:00:00Z");
        let noted = ended("w2");
        assert_eq!(noted.at, "2026-12-25T12:00:00Z", "what was noted stays");
        assert_eq!(noted.text(), "was let go: the rest is easy");
    }

    #[test]
    fn a_file_that_is_no_database_is_named_with_what_deleting_it_costs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("works.db");
        std::fs::write(&path, "no database, whatever its name says\n".repeat(200)).unwrap();
        let error = Db::open(&path).unwrap_err().to_string();
        assert!(
            error.contains(&path.display().to_string())
                && error.contains("Delete it")
                && error.contains("lost"),
            "{error}"
        );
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
