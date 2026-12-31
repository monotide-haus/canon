//! Old evidence on its way to the lake (`archive:` in the settings) and back.
//!
//! **There** ([`send`], once a day by [`daily`]): an evidence file whose records were all superseded and that has lain in the
//! archive for [`Archive::keep_days`]. In this order, and a step that fails ends the run of that repository:
//!
//! 1. The files are read from git's objects, without a lock, and each record is held to its digest.
//! 2. Their records go to the lake in parts and are read back. Each has to be there once, with the text it has here.
//! 3. One commit takes the files out of the archive and puts a summary of each in their place ([`evidence_file`]).
//!
//! Until that commit git has every record, so a server that dies at any step loses none. The next run finds the records that are
//! in the lake already and adds none of them again.
//!
//! **The thirty days** count from the day the file came into the archive: the last commit of the records that is older than
//! that has to hold it, in the same place with the same bytes.
//!
//! **Back** ([`Originals`]): what `canon query --history` shows of them, fetched for that one run.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead as _, BufReader, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use canon_model::evidence_file::{self, is_summary};
use chrono::{DateTime, Utc};
use ring::digest::{SHA256, digest};
use serde::Serialize;
use serde_json::{Value, json};

use crate::code;
use crate::git::Git;
use crate::http::Place;
use crate::lake::{LakeError, OldEvidence};
use crate::run::{RECORDS_REF, Records as _, Repository, StoreError, Writer};
use crate::store::{Entry, Store, at, entries, unavailable};

/// The evidence canon moved out of the ledger.
const EVIDENCE: &str = ".canon/archive/kind=evidence";
/// The folder in the server's data for what goes to the lake and comes from it.
pub(crate) const FOLDER: &str = "archive";
/// The most bytes of one part, unless one record is larger.
pub(crate) const PART: usize = 32 << 20;
const DAY: Duration = Duration::from_hours(24);
/// How long [`daily`] waits after a run that failed; twice as long after each that follows, up to [`LONGEST_PAUSE`]. The network of
/// a new pod was seen to take 6 to 7 seconds.
pub const FIRST_PAUSE: Duration = Duration::from_secs(10);
const LONGEST_PAUSE: Duration = Duration::from_hours(1);
/// How long a query waits for the originals. It is a part of its wait in the line ([`crate::line::Line::enter`]), so that both
/// and the run of canon end before a client gives the call up.
const FETCH: Duration = Duration::from_secs(45);
/// The most queries that have originals on the volume at a time. Each may hold a repository's whole old evidence there, and
/// whoever may read may ask.
const HISTORIES: usize = 4;
/// The name the server's own work is recorded under.
const SERVER: &str = "canon-server";

/// One row of the lake's table.
#[derive(Debug, Serialize)]
pub struct Row<'a> {
    repository: &'a str,
    scenario: Option<&'a str>,
    recorded_at: Option<&'a str>,
    result: Option<&'a str>,
    actor: Option<&'a str>,
    commit_sha: Option<&'a str>,
    digest: &'a str,
    /// The line of the file as it is.
    record: &'a str,
}

impl<'a> Row<'a> {
    fn of(repository: &'a str, digest: &'a str, line: &'a str, record: &'a Value) -> Row<'a> {
        let text = |name: &str| record[name].as_str();
        Row {
            repository,
            scenario: text("scenario_id"),
            recorded_at: text("at"),
            result: ["verification", "validation", "verdict"]
                .into_iter()
                .find_map(text),
            actor: record["actor"]["agent_id"].as_str(),
            commit_sha: text("evidence_sha"),
            digest,
            record: line,
        }
    }
}

type Hash = [u8; 32];

fn sha256(bytes: &[u8]) -> Hash {
    let mut hash = [0; 32];
    hash.copy_from_slice(digest(&SHA256, bytes).as_ref());
    hash
}

/// The records on their way: they are written to parts, and each full part goes to the lake.
struct Parts<'a> {
    lake: &'a dyn OldEvidence,
    folder: &'a Path,
    repository: String,
    file: Option<BufWriter<File>>,
    bytes: usize,
    /// The records of the part that is open: the hash of the text by the hash of the identity.
    open: HashMap<Hash, Hash>,
    /// Every record of the run, so that one that stands in two files goes once.
    sent: HashSet<Hash>,
}

impl<'a> Parts<'a> {
    fn new(lake: &'a dyn OldEvidence, folder: &'a Path, repository: &Repository) -> Parts<'a> {
        Parts {
            lake,
            folder,
            repository: repository.to_string(),
            file: None,
            bytes: 0,
            open: HashMap::new(),
            sent: HashSet::new(),
        }
    }

    fn part(&self) -> PathBuf {
        self.folder.join("part.json")
    }

    fn add(&mut self, identity: &str, line: &str, record: &Value) -> Result<(), StoreError> {
        let id = sha256(identity.as_bytes());
        if !self.sent.insert(id) {
            return Ok(());
        }
        let row = serde_json::to_vec(&Row::of(&self.repository, identity, line, record))
            .map_err(|problem| unavailable(format!("a row does not serialize: {problem}")))?;
        if self.bytes > 0 && self.bytes + row.len() > PART {
            self.send()?;
        }
        let path = self.part();
        if self.file.is_none() {
            self.file = Some(BufWriter::new(at("write", &path, File::create(&path))?));
        }
        if let Some(file) = &mut self.file {
            at(
                "write",
                &path,
                file.write_all(&row).and_then(|()| file.write_all(b"\n")),
            )?;
        }
        self.bytes += row.len() + 1;
        self.open.insert(id, sha256(line.as_bytes()));
        Ok(())
    }

    /// Send the open part and compare what the lake then has with it.
    fn send(&mut self) -> Result<(), StoreError> {
        let Some(mut file) = self.file.take() else {
            return Ok(());
        };
        let path = self.part();
        at("write", &path, file.flush())?;
        drop(file);
        let seen = self.folder.join("seen.csv");
        self.lake.put(&path, &seen).map_err(lake_failed)?;
        let mut left = std::mem::take(&mut self.open);
        self.bytes = 0;
        let differs =
            |what: String| unavailable(format!("the lake does not hold what was sent: {what}"));
        for line in BufReader::new(at("read", &seen, File::open(&seen))?).lines() {
            let line = at("read", &seen, line)?;
            let (identity, text) = line
                .split_once(',')
                .ok_or_else(|| differs("an answer of another form".to_string()))?;
            let expected = left
                .remove(&sha256(identity.as_bytes()))
                .ok_or_else(|| differs(format!("{identity} is there twice")))?;
            if crate::uploads::hex(&expected) != text {
                return Err(differs(format!("{identity} has another text")));
            }
        }
        if left.is_empty() {
            Ok(())
        } else {
            Err(differs(format!("{} record(s) are not there", left.len())))
        }
    }
}

fn lake_failed(failure: LakeError) -> StoreError {
    unavailable(format!("the lake: {failure}"))
}

/// The records in `bytes`, an evidence file, with their lines; `None` when canon would refuse one of them. The summary of a refused
/// record would read as a good one, so the gate would no longer name it.
fn records(bytes: &[u8]) -> Option<Vec<(String, &str, Value)>> {
    let text = std::str::from_utf8(bytes).ok()?;
    text.lines()
        .map(|line| {
            let record = evidence_file::check(line.as_bytes()).ok()?.0;
            Some((evidence_file::identity(&record), line, record))
        })
        .collect()
}

fn blob(folder: &Path, blob: &str) -> Result<Vec<u8>, StoreError> {
    Ok(Git::new(folder, ["cat-file", "blob", blob]).run()?)
}

/// The evidence files of the archive in `treeish`, by path. A summary is one as well.
fn archived(folder: &Path, treeish: &str) -> Result<BTreeMap<String, String>, StoreError> {
    let files = entries(folder, treeish, &[EVIDENCE.to_string()])?;
    Ok(files
        .into_iter()
        .filter(|file| file.path.ends_with(".jsonl"))
        .map(|Entry { path, blob, .. }| (path, blob))
        .collect())
}

/// The files that lay in the archive `keep_days` before `now` and still do.
fn old_enough(
    folder: &Path,
    keep_days: u32,
    now: DateTime<Utc>,
) -> Result<BTreeMap<String, String>, StoreError> {
    let mut files = archived(folder, RECORDS_REF)?;
    files.retain(|path, _| !is_summary(Path::new(path)));
    if files.is_empty() {
        return Ok(files);
    }
    let day = now - chrono::Duration::days(i64::from(keep_days));
    let before = format!("--before={}", day.timestamp());
    let args = [
        "rev-list",
        "--first-parent",
        "-1",
        &before,
        RECORDS_REF,
        "--",
    ];
    let then = Git::new(folder, args).text()?;
    if then.is_empty() {
        return Ok(BTreeMap::new());
    }
    let then = archived(folder, &then)?;
    files.retain(|path, blob| then.get(path) == Some(blob));
    Ok(files)
}

/// A folder of its own for one use, empty; it goes with the value.
#[derive(Debug)]
struct Workplace(PathBuf);

impl Workplace {
    fn new(data: &Path) -> Result<Workplace, StoreError> {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let folder = data.join(FOLDER);
        at("make", &folder, fs::create_dir_all(&folder))?;
        loop {
            let place = folder.join(format!(
                "{}.{}",
                std::process::id(),
                MADE.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&place) {
                Ok(()) => return Ok(Workplace(place)),
                // the process of another container on the same volume may have this number too
                Err(cause) if cause.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(cause) => return at("make", &place, Err(cause)),
            }
        }
    }
}

impl Drop for Workplace {
    fn drop(&mut self) {
        // what stays goes at the server's next start
        drop(fs::remove_dir_all(&self.0));
    }
}

/// The turn to send, which one process has at a time. `None`: another one is at it.
fn turn(data: &Path) -> Result<Option<File>, StoreError> {
    let folder = data.join(FOLDER);
    at("make", &folder, fs::create_dir_all(&folder))?;
    let path = folder.join("lock");
    let mut options = OpenOptions::new();
    options.create(true).truncate(false).write(true);
    let file = at("open", &path, options.open(&path))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(cause)) => at("lock", &path, Err(cause)),
    }
}

/// Remove what a server that died left in the folder. For the start of the server: it is the one process that serves.
pub fn sweep(data: &Path) -> Result<(), StoreError> {
    let folder = data.join(FOLDER);
    let Ok(listed) = fs::read_dir(&folder) else {
        return Ok(());
    };
    // an operator's own run beside the server has its files there
    let Some(_turn) = turn(data)? else {
        return Ok(());
    };
    for entry in listed.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            at("remove", &entry.path(), fs::remove_dir_all(entry.path()))?;
        }
    }
    Ok(())
}

/// A summary that waits for the commit.
struct Summary {
    /// The file it stands for, relative to the folder of the repository, and its own place there.
    original: String,
    place: PathBuf,
    /// Where it waits: together they are nearly as large as the originals.
    file: PathBuf,
}

/// Put each summary in the place of its original below `folder`.
fn replace(folder: &Path, summaries: &[Summary]) -> Result<(), StoreError> {
    for summary in summaries {
        let original = folder.join(&summary.original);
        // `canon-server migrate` may have been faster
        if !at("read", &original, original.try_exists())? {
            continue;
        }
        let place = folder.join(&summary.place);
        at("write", &place, fs::copy(&summary.file, &place))?;
        at("remove", &original, fs::remove_file(&original))?;
    }
    Ok(())
}

/// Send the old evidence of `repository` to `lake`: what went. Nothing is run and nothing is written when no file is old enough.
///
/// # Errors
/// [`StoreError::Unavailable`] when another run is at it, the lake or git fails, or the lake does not hold what it was sent; what
/// a write of the repository answers otherwise. The records in git are then as they were.
pub fn send(
    store: &Store,
    lake: &dyn OldEvidence,
    repository: &Repository,
    keep_days: u32,
    now: DateTime<Utc>,
) -> Result<Value, StoreError> {
    let folder = store.folder(repository)?;
    let files = old_enough(&folder, keep_days, now)?;
    let mut report = json!({"repository": repository.to_string(), "files": 0, "records": 0, "bytes": 0, "summaryBytes": 0});
    if files.is_empty() {
        return Ok(report);
    }
    let _turn = turn(store.data())?.ok_or_else(|| unavailable("another run sends old evidence"))?;
    let place = Workplace::new(store.data())?;
    let mut parts = Parts::new(lake, &place.0, repository);
    let mut summaries: Vec<Summary> = Vec::new();
    let mut unsound = Vec::new();
    let (mut bytes, mut summary_bytes) = (0, 0);
    for (path, name) in files {
        let text = blob(&folder, &name)?;
        let found = evidence_file::is_as_named(Path::new(&path), &text)
            .then(|| records(&text))
            .flatten();
        let Some(found) = found else {
            // the gate names it; a record somebody changed goes nowhere
            unsound.push(path);
            continue;
        };
        let mut summary = Vec::with_capacity(text.len());
        for (identity, line, record) in &found {
            parts.add(identity, line, record)?;
            serde_json::to_writer(&mut summary, &evidence_file::summary(record))
                .map_err(|problem| unavailable(format!("a summary: {problem}")))?;
            summary.push(b'\n');
        }
        let below = evidence_file::summary_place(&summary)
            .ok_or_else(|| unavailable(format!("{path} has no time")))?;
        bytes += text.len();
        summary_bytes += summary.len();
        let file = place.0.join(format!("{}.summary", summaries.len()));
        at("write", &file, fs::write(&file, summary))?;
        summaries.push(Summary {
            original: path,
            place: Path::new(EVIDENCE).join(below),
            file,
        });
    }
    parts.send()?;
    if !unsound.is_empty() {
        report["unsound"] = json!(unsound);
    }
    if summaries.is_empty() {
        return Ok(report);
    }

    let commit = code::tip(&folder)?
        .ok_or_else(|| unavailable("the default branch of the product is not known"))?;
    let writer = Writer {
        token: SERVER,
        actor: "",
        session: "",
        call: "",
    };
    let mut failed = None;
    let mut run = |folder: &crate::run::Folder<'_>| {
        failed = replace(folder.path, &summaries).err();
        failed.is_none()
    };
    let revision = store.write(repository, &commit, &writer, "archive", &[], &mut run)?;
    if let Some(failure) = failed {
        return Err(failure);
    }
    report["files"] = json!(summaries.len());
    report["records"] = json!(parts.sent.len());
    report["bytes"] = json!(bytes);
    report["summaryBytes"] = json!(summary_bytes);
    report["revision"] = json!(revision);
    Ok(report)
}

/// Give a lake that lost them the originals of every summary of `repository` again, from the files the history of the records
/// still has: how many there are, and how many the history does not have. Nothing changes in the repository.
///
/// # Errors
/// As [`send`].
pub fn refill(
    store: &Store,
    lake: &dyn OldEvidence,
    repository: &Repository,
) -> Result<Value, StoreError> {
    let folder = store.folder(repository)?;
    let _turn = turn(store.data())?.ok_or_else(|| unavailable("another run sends old evidence"))?;
    let place = Workplace::new(store.data())?;
    let mut wanted: HashSet<String> = HashSet::new();
    for (path, name) in archived(&folder, RECORDS_REF)? {
        if is_summary(Path::new(&path)) {
            let text = blob(&folder, &name)?;
            let broken = || {
                unavailable(format!(
                    "{path} is not the summary canon wrote; `canon gate check` says more, and what it stands for cannot be told"
                ))
            };
            if !evidence_file::is_as_named(Path::new(&path), &text) {
                return Err(broken());
            }
            for line in text
                .split(|byte| *byte == b'\n')
                .filter(|line| !line.is_empty())
            {
                let summary = evidence_file::check_summary(line).ok().ok_or_else(broken)?;
                wanted.insert(evidence_file::identity(&summary.0));
            }
        }
    }
    let mut parts = Parts::new(lake, &place.0, repository);
    // `:<mode> <mode> <blob> <blob> D`, a tab and the path
    let args = [
        "log",
        "--first-parent",
        "--no-renames",
        "--diff-filter=D",
        "--format=",
        "--raw",
        "-r",
        "--no-abbrev",
        RECORDS_REF,
        "--",
        EVIDENCE,
    ];
    let removed = Git::new(&folder, args).text()?;
    for line in removed.lines() {
        let Some((facts, path)) = line.split_once('\t') else {
            continue;
        };
        if wanted.is_empty() || !path.ends_with(".jsonl") || is_summary(Path::new(path)) {
            continue;
        }
        let name = facts.split(' ').nth(2).unwrap_or_default();
        let text = blob(&folder, name)?;
        for (identity, line, record) in records(&text).unwrap_or_default() {
            if wanted.remove(&identity) {
                parts.add(&identity, line, &record)?;
            }
        }
    }
    parts.send()?;
    Ok(json!({
        "repository": repository.to_string(),
        "records": parts.sent.len(),
        "missing": wanted.len(),
    }))
}

/// [`send`] for every repository, one line of the log for each that had something to send or failed. Whether none failed.
fn round(store: &Store, lake: &dyn OldEvidence, keep_days: u32) -> bool {
    let mut whole = true;
    let repositories = store.repositories().unwrap_or_else(|failure| {
        whole = false;
        eprintln!(
            "{}",
            json!({"event": "archive", "error": failure.to_string()})
        );
        Vec::new()
    });
    for repository in repositories {
        let line = match send(store, lake, &repository, keep_days, Utc::now()) {
            Ok(report) if report["files"] == 0 && report["unsound"].is_null() => continue,
            Ok(mut report) => {
                report["event"] = json!("archive");
                report
            }
            Err(failure) => {
                whole = false;
                json!({"event": "archive", "repository": repository.to_string(), "error": failure.to_string()})
            }
        };
        eprintln!("{line}");
    }
    whole
}

/// Send old evidence once a day, for a thread of the serving process. A server that is started again does not begin a new day.
/// A run that failed is no run of the day: it is tried again after `pause` ([`FIRST_PAUSE`]), then after twice that, and so on.
/// It does not return.
pub fn daily(store: &Store, lake: &dyn OldEvidence, keep_days: u32, pause: Duration) {
    let last = store.data().join(FOLDER).join("last-run");
    let mut next_pause = pause;
    loop {
        let ran = last.metadata().and_then(|meta| meta.modified()).ok();
        let age = ran.and_then(|at| SystemTime::now().duration_since(at).ok());
        if let Some(left) = age.and_then(|age| DAY.checked_sub(age)) {
            std::thread::sleep(left);
            next_pause = pause;
        }
        if !round(store, lake, keep_days) {
            std::thread::sleep(next_pause);
            next_pause = (next_pause * 2).min(LONGEST_PAUSE);
            continue;
        }
        next_pause = pause;
        let noted =
            fs::create_dir_all(store.data().join(FOLDER)).and_then(|()| fs::write(&last, ""));
        if noted.is_err() {
            // without the note the loop would not wait
            std::thread::sleep(DAY);
        }
    }
}

/// The originals of moved evidence for the queries of clients.
#[derive(Debug, Clone)]
pub struct Originals {
    lake: Arc<dyn OldEvidence>,
    data: PathBuf,
    within: Duration,
    /// The queries whose files are on the volume, or on their way there.
    open: Arc<AtomicUsize>,
}

/// Why a query has no originals.
#[derive(Debug, thiserror::Error)]
pub enum NoOriginals {
    /// [`HISTORIES`] queries are at it already.
    #[error("other queries have all the places for old evidence")]
    Taken,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// A file with originals. It goes with the value.
#[derive(Debug)]
pub struct Fetched {
    asked: Instant,
    _workplace: Workplace,
    path: PathBuf,
    _place: Place,
}

impl Fetched {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// When the query asked for them.
    pub fn asked(&self) -> Instant {
        self.asked
    }
}

impl Originals {
    pub fn new(lake: Arc<dyn OldEvidence>, data: &Path) -> Originals {
        Originals {
            lake,
            data: data.to_path_buf(),
            within: FETCH,
            open: Arc::default(),
        }
    }

    /// The same with another time for one query, for tests.
    #[must_use]
    pub fn within(mut self, within: Duration) -> Originals {
        self.within = within;
        self
    }

    /// The originals of `repository` at or after `since`.
    ///
    /// # Errors
    /// [`NoOriginals::Taken`] when [`HISTORIES`] queries are at it already; else when the lake does not give them in time.
    pub fn fetch(
        &self,
        repository: &Repository,
        since: Option<DateTime<Utc>>,
    ) -> Result<Fetched, NoOriginals> {
        let asked = Instant::now();
        let place = Place::take(&self.open, HISTORIES).ok_or(NoOriginals::Taken)?;
        let workplace = Workplace::new(&self.data)?;
        let path = workplace.0.join("originals.jsonl");
        self.lake
            .fetch(repository, since, &path, self.within)
            .map_err(lake_failed)?;
        Ok(Fetched {
            asked,
            _workplace: workplace,
            path,
            _place: place,
        })
    }
}

/// Whether the folder of a repository has a summary of moved evidence.
pub(crate) fn has_moved(folder: &Path) -> bool {
    let months = fs::read_dir(folder.join(EVIDENCE)).into_iter().flatten();
    months
        .flatten()
        .flat_map(|month| fs::read_dir(month.path()).into_iter().flatten().flatten())
        .any(|file| is_summary(&file.path()))
}
