//! The DuckLake that keeps old evidence (`archive:` in the settings): one table for all repositories, its catalogue in Postgres
//! and its files in an S3 bucket. [`crate::archive`] moves files there and reads originals back.
//!
//! # How DuckDB runs
//! As a child process, the `duckdb` CLI with three extensions beside it ([`Archive::duckdb`]); nothing is downloaded when it runs.
//! It gets its script on stdin and writes what it found to files on the server's volume. It has [`MEMORY`], one thread and the
//! lowest priority, and there is at most one at a time on a volume, whichever process starts it ([`Lake::alone`]).
//!
//! # What it is told, and where that shows
//! - The catalogue's address and the bucket's key are read from their files at each use. They stand in the script and nowhere
//!   else: no argument, no variable of the environment, no file. DuckDB repeats the whole address in an error, so what it says is
//!   never passed on: a [`LakeError`] has the step that failed and one of [`CAUSES`].
//! - A value of a record or a request is never part of the script. It comes as a row of a JSON file the script reads.
//!
//! # A record is there once
//! DuckLake has no unique key. [`Lake::put`] adds the rows the table does not have, and its commit fails when any other came after
//! the state it looked at (`ducklake_max_retry_count = 0`). Then it looks again.

use std::fs::{self, File, TryLockError};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::config::Archive;
use crate::run::{finish, Repository};

/// What DuckDB may use beside its own code: all that [`crate::archive::PART`] needs.
const MEMORY: &str = "256MB";
/// How long DuckDB may work on one part.
const PUT: Duration = Duration::from_mins(10);
/// How often a part is tried that another writer of the lake was faster than.
const TRIES: u32 = 4;

/// Why the lake did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LakeError {
    /// A file of the settings cannot be read, or DuckDB does not start.
    #[error("{0}")]
    Setup(String),
    /// Another call has DuckDB, and it is not done in time.
    #[error("DuckDB is at work for another call")]
    Busy,
    #[error("DuckDB did not end within {} s", .0.as_secs())]
    Stopped(Duration),
    #[error("while it was to {step}: {cause}")]
    Failed {
        step: &'static str,
        cause: &'static str,
    },
}

/// What DuckDB says when it fails, in lower case, and what the log says instead. The first that fits counts.
const CAUSES: [(&str, &str); 16] = [
    ("maximum retry count", FASTER),
    // two servers at a lake nobody has used: both make the table
    ("transaction conflict", FASTER),
    (
        "password authentication failed",
        "the catalogue refuses the user or the password",
    ),
    ("no pg_hba.conf entry", "the catalogue refuses this server"),
    (
        "catalog version",
        "the DuckLake has the format of another version than this server's DuckDB",
    ),
    (
        "data_path",
        "the DuckLake was made with another `archive.dataPath`",
    ),
    ("database \"", "the catalogue has no such database"),
    ("connection to server", "the catalogue does not answer"),
    ("connect to postgres", "the catalogue does not answer"),
    ("http 403", "the bucket refuses the key"),
    ("http 400", "the bucket refuses the key"),
    (
        "http 404",
        "there is no such bucket, or a file of it is gone",
    ),
    ("out of memory", "it needs more memory than it may use"),
    ("no space left", "the volume is full"),
    ("s3", "the bucket does not answer"),
    ("http", "the bucket does not answer"),
];
const FASTER: &str = "another writer of the lake was faster";

/// The steps of a script, as it prints them before it starts each.
const STEPS: [&str; 5] = [
    "load its extensions",
    "open the lake",
    "add the records",
    "read the records back",
    "read the records",
];

/// Where old evidence goes and comes from. [`Lake`] is the one there is; a test has another.
pub trait OldEvidence: Send + Sync + std::fmt::Debug {
    /// Add the rows of `part` ([`crate::archive::Row`], one JSON object a line, all of one repository) the store does not have, and write to `seen` for
    /// each record of `part` that is there now `<digest>,<sha256 of its text>`, read back from the store.
    ///
    /// # Errors
    /// [`LakeError`]: the part is there whole or not at all, and `seen` counts for nothing.
    fn put(&self, part: &Path, seen: &Path) -> Result<(), LakeError>;

    /// Write the records of `repository` at or after `since` to `out`, each as it was, one a line.
    ///
    /// # Errors
    /// [`LakeError`]: `out` then counts for nothing.
    fn fetch(
        &self,
        repository: &Repository,
        since: Option<chrono::DateTime<chrono::Utc>>,
        out: &Path,
        within: Duration,
    ) -> Result<(), LakeError>;
}

/// The lake of the settings.
#[derive(Debug)]
pub struct Lake {
    settings: Archive,
    /// Locked by the call that has DuckDB; the lock goes with the process that holds it.
    lock: PathBuf,
}

/// `text` as a string of SQL.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn path(path: &Path) -> Result<String, LakeError> {
    let text = path.to_str().filter(|text| !text.contains(['\n', '\0']));
    text.map(quoted)
        .ok_or_else(|| LakeError::Setup(format!("{} is not a usable path", path.display())))
}

/// The one value in the file that `archive.<setting>` names.
fn secret(setting: &str, file: &Path) -> Result<String, LakeError> {
    let wrong = |problem: &str| {
        LakeError::Setup(format!(
            "the file of `archive.{setting}`, {}, {problem}",
            file.display()
        ))
    };
    let text = fs::read_to_string(file)
        .map_err(|cause| wrong(&format!("cannot be read: {}", cause.kind())))?;
    let text = text.trim();
    if text.is_empty() || text.contains(['\n', '\0']) {
        return Err(wrong("does not hold one line"));
    }
    Ok(text.to_string())
}

/// The step the script was at and why it failed, from what DuckDB printed.
fn failure(stdout: &[u8], stderr: &[u8]) -> LakeError {
    let printed = String::from_utf8_lossy(stdout);
    let step = STEPS
        .into_iter()
        .filter_map(|step| Some((printed.rfind(step)?, step)))
        .max()
        .map_or("start", |(_, step)| step);
    let said = String::from_utf8_lossy(stderr).to_lowercase();
    let cause = CAUSES
        .iter()
        .find(|(words, _)| said.contains(words))
        .map_or("DuckDB refused it", |(_, cause)| cause);
    LakeError::Failed { step, cause }
}

impl Lake {
    /// The lake of `settings` for a server that keeps its data in `data`.
    pub fn new(settings: Archive, data: &Path) -> Lake {
        Lake {
            settings,
            lock: data.join(crate::archive::FOLDER).join("duckdb.lock"),
        }
    }

    /// The right to run DuckDB, once no other call has it.
    fn alone(&self, deadline: Instant) -> Result<File, LakeError> {
        let wrong =
            |cause: std::io::Error| LakeError::Setup(format!("{}: {cause}", self.lock.display()));
        if let Some(folder) = self.lock.parent() {
            fs::create_dir_all(folder).map_err(wrong)?;
        }
        let file = File::create(&self.lock).map_err(wrong)?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::Error(cause)) => return Err(wrong(cause)),
                Err(TryLockError::WouldBlock) if Instant::now() >= deadline => {
                    return Err(LakeError::Busy)
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }

    /// The start of every script: the limits, the extensions, the key of the bucket and the lake as `lake`.
    fn opening(&self, folder: &Path, options: &str) -> Result<String, LakeError> {
        let settings = &self.settings;
        let mut script = format!(
            ".bail on\n.mode list\n.headers off\n.print {}\n\
             SET autoinstall_known_extensions = false;\nSET autoload_known_extensions = false;\n\
             SET memory_limit = '{MEMORY}';\nSET threads = 1;\nSET temp_directory = {};\n\
             SET preserve_insertion_order = false;\nSET enable_external_file_cache = false;\n",
            STEPS[0],
            path(folder)?,
        );
        for extension in ["ducklake", "postgres_scanner", "httpfs"] {
            let file = settings
                .duckdb
                .join(format!("{extension}.duckdb_extension"));
            script.push_str(&format!("LOAD {};\n", path(&file)?));
        }
        let mut bucket = vec![
            format!(
                "KEY_ID {}",
                quoted(&secret("accessKeyIdFile", &settings.access_key_id_file)?)
            ),
            format!(
                "SECRET {}",
                quoted(&secret(
                    "secretAccessKeyFile",
                    &settings.secret_access_key_file
                )?)
            ),
            format!("REGION {}", quoted(&settings.region)),
        ];
        if let Some((scheme, host)) = settings
            .endpoint
            .as_deref()
            .and_then(|url| url.split_once("://"))
        {
            bucket.push(format!("ENDPOINT {}", quoted(host)));
            bucket.push(format!("USE_SSL {}", scheme == "https"));
            bucket.push("URL_STYLE 'path'".to_string());
        }
        let catalogue = secret("catalogFile", &settings.catalog_file)?;
        script.push_str(&format!(
            "CREATE SECRET bucket (TYPE s3, {});\n.print {}\nSET ducklake_max_retry_count = 0;\n\
             ATTACH {} AS lake (DATA_PATH {}, DATA_INLINING_ROW_LIMIT 0{options});\n",
            bucket.join(", "),
            STEPS[1],
            quoted(&format!("ducklake:postgres:{catalogue}")),
            quoted(&settings.data_path),
        ));
        Ok(script)
    }

    /// Run `script` after [`Lake::opening`], with `folder` for what DuckDB puts on the disk.
    fn run(
        &self,
        folder: &Path,
        options: &str,
        script: &str,
        deadline: Instant,
    ) -> Result<(), LakeError> {
        let limit = deadline.saturating_duration_since(Instant::now());
        let script = self.opening(folder, options)? + script;
        let start =
            |cause: std::io::Error| LakeError::Setup(format!("DuckDB does not start: {cause}"));
        let mut child = Command::new("nice")
            .args(["-n", "19"])
            .arg(self.settings.duckdb.join("duckdb"))
            .args(["-batch", "-init", "/dev/null"])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", folder)
            .env("TMPDIR", folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(start)?;
        if let Some(mut pipe) = child.stdin.take() {
            // DuckDB may end without reading it all; its exit status says whether that is a failure
            std::thread::spawn(move || drop(pipe.write_all(script.as_bytes())));
        }
        let (stdout, stderr, status) = finish(&mut child, deadline)
            .map_err(start)?
            .ok_or(LakeError::Stopped(limit))?;
        if status.success() {
            Ok(())
        } else {
            Err(failure(&stdout, &stderr))
        }
    }
}

/// The columns of the table, which are the members of a [`crate::archive::Row`].
const COLUMNS: &str =
    "{repository: 'VARCHAR', scenario: 'VARCHAR', recorded_at: 'TIMESTAMPTZ', result: 'VARCHAR', \
actor: 'VARCHAR', commit_sha: 'VARCHAR', digest: 'VARCHAR', record: 'VARCHAR'}";

impl OldEvidence for Lake {
    fn put(&self, part: &Path, seen: &Path) -> Result<(), LakeError> {
        let folder = part.parent().unwrap_or_else(|| Path::new("."));
        let part = format!(
            "read_json({}, format = 'newline_delimited', maximum_object_size = 67108864, columns = {COLUMNS})",
            path(part)?
        );
        let script = format!(
            ".print {}\n\
             CREATE TABLE IF NOT EXISTS lake.evidence (repository VARCHAR NOT NULL, scenario VARCHAR, recorded_at TIMESTAMPTZ, \
             result VARCHAR, actor VARCHAR, commit_sha VARCHAR, digest VARCHAR NOT NULL, record JSON NOT NULL);\n\
             SET VARIABLE repository = (SELECT any_value(repository) FROM {part});\n\
             BEGIN;\n\
             INSERT INTO lake.evidence BY NAME SELECT * FROM {part} AS new WHERE NOT EXISTS (SELECT 1 FROM lake.evidence AS held \
             WHERE held.repository = getvariable('repository') AND held.repository = new.repository AND held.digest = new.digest);\n\
             COMMIT;\n\
             .print {}\n\
             COPY (SELECT held.digest, sha256(CAST(held.record AS VARCHAR)) FROM lake.evidence AS held SEMI JOIN {part} AS new \
             ON held.repository = new.repository AND held.digest = new.digest WHERE held.repository = getvariable('repository')) \
             TO {} (FORMAT csv, HEADER false);\n",
            STEPS[2],
            STEPS[3],
            path(seen)?,
        );
        let mut tries = 0;
        loop {
            tries += 1;
            let deadline = Instant::now() + PUT;
            let alone = self.alone(deadline)?;
            let done = self.run(folder, "", &script, deadline);
            drop(alone);
            match done {
                Err(LakeError::Failed { cause, .. }) if cause == FASTER && tries < TRIES => {
                    std::thread::sleep(Duration::from_millis(200) * tries);
                }
                done => return done,
            }
        }
    }

    fn fetch(
        &self,
        repository: &Repository,
        since: Option<chrono::DateTime<chrono::Utc>>,
        out: &Path,
        within: Duration,
    ) -> Result<(), LakeError> {
        let folder = out.parent().unwrap_or_else(|| Path::new("."));
        let asked = folder.join("asked.json");
        // the lake keeps microseconds and canon asks for nanoseconds; canon itself leaves out what is too old
        let since = since.map(|since| (since - chrono::Duration::milliseconds(1)).to_rfc3339());
        let ask = json!({"repository": repository.to_string(), "since": since});
        fs::write(&asked, ask.to_string())
            .map_err(|cause| LakeError::Setup(format!("cannot write a question: {cause}")))?;
        let script = format!(
            "CREATE TEMP TABLE asked AS SELECT * FROM read_json({}, columns = {{repository: 'VARCHAR', since: 'TIMESTAMPTZ'}});\n\
             SET VARIABLE repository = (SELECT repository FROM asked);\n\
             SET VARIABLE since = (SELECT coalesce(since, '-infinity') FROM asked);\n\
             .print {}\n\
             COPY (SELECT CAST(record AS VARCHAR) FROM lake.evidence WHERE repository = getvariable('repository') \
             AND (recorded_at IS NULL OR recorded_at >= getvariable('since'))) \
             TO {} (FORMAT csv, HEADER false, QUOTE '', ESCAPE '', DELIMITER E'\\x01');\n",
            path(&asked)?,
            STEPS[4],
            path(out)?,
        );
        let deadline = Instant::now() + within;
        let _alone = self.alone(deadline)?;
        self.run(folder, ", READ_ONLY", &script, deadline)
    }
}
