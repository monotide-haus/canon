//! What this machine keeps of the works of a canon server, in `canon/works/` of the user's state directory, beside the keys of
//! [`super::pending`]. Each repository of each server has a folder:
//!
//! | place | holds |
//! |---|---|
//! | `kept/<ulid>/call.json` | a `works open` or `works save` that has no answer yet or was refused, with its key; the names sort by time |
//! | `kept/<ulid>/file`, `…/rows` | the files the call names, as they were given |
//! | `turns/<ulid>` | the lock of the process that works on that call |
//! | `saved/<work>.<caller>` | the name of the last draft of a caller that the server took |
//! | `told/<caller>/<ulid>.json` | what a caller has to be told about a call of its own that another one sent |
//! | `held/<work>.<caller>.json` | the number of the hold a caller has on a work |
//! | `copies/<work>.<caller>.json` | the work as it was when that caller last took or saved it, to be read while the server is away |
//!
//! A kept call holds its key itself, so [`super::pending`] has none for it. It stays until the server took it or somebody gives
//! it up. The folders are for their owner alone, since a call can be about a private work.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::address::Address;
use super::client::Upload;
use crate::json_out::Warning;
use crate::works::report::WorkReport;

/// The version of [`Call`] this canon writes and reads.
const SCHEMA: u32 = 1;
const CALL: &str = "call.json";
/// How the name of a folder or file begins that is not whole yet.
const PART: &str = ".part-";

/// Who makes a call, as its headers say it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Who {
    pub(crate) actor: Option<String>,
    pub(crate) session: Option<String>,
    pub(crate) role: Option<String>,
}

impl Who {
    /// A name for a file about this caller.
    fn digest(&self) -> String {
        let whole = format!(
            "{}\0{}",
            self.actor.as_deref().unwrap_or_default(),
            self.session.as_deref().unwrap_or_default()
        );
        crate::brief_approve::sha256_hex(whole.as_bytes())[..12].to_string()
    }

    /// Whether both are one caller; the role does not count.
    pub(crate) fn is(&self, other: &Who) -> bool {
        (&self.actor, &self.session) == (&other.actor, &other.session)
    }
}

/// What canon said when it refused a kept call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Refusal {
    pub(crate) code: String,
    pub(crate) message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) hint: Option<String>,
}

/// A file of a call: the argument that names it, which is its name in the folder too, and what the server calls it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Held {
    argument: String,
    sent_as: String,
}

/// A call that is kept.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Call {
    schema: u32,
    pub(crate) operation: String,
    /// The work it opens, or whose draft it saves, as the caller named that.
    pub(crate) work: String,
    /// RFC 3339.
    pub(crate) at: String,
    pub(crate) key: String,
    /// The digest of the whole request, by which the same command finds it.
    pub(crate) fingerprint: String,
    pub(crate) document: Map<String, Value>,
    files: Vec<Held>,
    pub(crate) who: Who,
    /// The form the first attempt asked for: the server takes a repeat in another form for another request.
    pub(crate) output: String,
    /// Whether the server may have taken it without this machine hearing of it.
    pub(crate) maybe_taken: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) refused: Option<Refusal>,
}

impl Call {
    pub(crate) fn is_opening(&self) -> bool {
        self.operation == "works.open"
    }
}

/// What a new kept call is made of.
pub(crate) struct Request<'a> {
    pub(crate) operation: &'a str,
    pub(crate) work: &'a str,
    pub(crate) at: String,
    pub(crate) key: &'a str,
    pub(crate) fingerprint: &'a str,
    pub(crate) document: &'a Map<String, Value>,
    pub(crate) files: &'a BTreeMap<String, Upload>,
    pub(crate) who: &'a Who,
    pub(crate) output: &'a str,
}

/// A kept call this process works on. No other one does until this is dropped.
#[derive(Debug)]
pub(crate) struct Entry {
    dir: PathBuf,
    pub(crate) call: Call,
    _turn: Turn,
}

/// The lock of the process that works on a kept call.
#[derive(Debug)]
struct Turn(File);

impl Drop for Turn {
    fn drop(&mut self) {
        // closing the file is not enough: a process that is being started at this moment has it open too, and the lock with it
        let _ = self.0.unlock();
    }
}

impl Entry {
    /// What names it: the work of an opening, else its folder.
    pub(crate) fn id(&self) -> String {
        id_of(&self.dir, &self.call)
    }

    /// Where the file the argument `argument` names lies.
    pub(crate) fn file(&self, argument: &str) -> PathBuf {
        self.dir.join(argument)
    }

    /// The document of the call with the files where they lie here, for a command line that runs as it stands.
    pub(crate) fn document_here(&self) -> Map<String, Value> {
        document_here(&self.dir, &self.call)
    }

    /// The files of the call, by what the server calls them.
    pub(crate) fn files(&self) -> io::Result<BTreeMap<String, Upload>> {
        self.call
            .files
            .iter()
            .map(|held| {
                let place = self.file(&held.argument);
                let bytes = fs::read(&place)?;
                let upload = Upload::new(place.display().to_string(), held.argument.clone(), bytes);
                Ok((held.sent_as.clone(), upload))
            })
            .collect()
    }

    /// Writes down what became of the call.
    pub(crate) fn note(&mut self, change: impl FnOnce(&mut Call)) {
        change(&mut self.call);
        // one that cannot be written is sent again, which the key makes harmless
        let _ = write_call(&self.dir, &self.call);
    }

    /// Forgets the call.
    pub(crate) fn remove(self) {
        // out of sight in one step, so that nobody finds a half of it
        let gone = self.dir.with_file_name(format!("{PART}{}", ulid()));
        if fs::rename(&self.dir, &gone).is_ok() {
            let _ = fs::remove_dir_all(gone);
            let _ = fs::remove_file(turn_of(&self.dir));
        }
    }
}

fn id_of(dir: &Path, call: &Call) -> String {
    if call.is_opening() {
        return call.work.clone();
    }
    name_of(dir)
}

fn name_of(dir: &Path) -> String {
    dir.file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned())
}

fn document_here(dir: &Path, call: &Call) -> Map<String, Value> {
    let mut document = call.document.clone();
    for held in &call.files {
        let place = dir.join(&held.argument).display().to_string();
        document.insert(held.argument.clone(), place.into());
    }
    document
}

/// A kept call as it is shown, without a turn on it.
#[derive(Debug)]
pub(crate) struct Shown {
    pub(crate) id: String,
    pub(crate) call: Call,
    pub(crate) dir: PathBuf,
}

impl Shown {
    /// Its folder's name; a later call has a greater one.
    fn name(&self) -> String {
        name_of(&self.dir)
    }

    /// The call for this process; `None` when another one has it or it is gone.
    pub(crate) fn take(&self) -> Option<Entry> {
        let turn = turn(&self.dir)?;
        // it may have changed until the turn was had
        let call = read_call(&self.dir)?;
        Some(Entry {
            dir: self.dir.clone(),
            call,
            _turn: turn,
        })
    }

    /// What the caller wrote: the folder of an opening, the file of a draft.
    pub(crate) fn place(&self) -> PathBuf {
        if self.call.is_opening() {
            self.dir.clone()
        } else {
            self.dir.join("file")
        }
    }

    pub(crate) fn document_here(&self) -> Map<String, Value> {
        document_here(&self.dir, &self.call)
    }
}

/// The hold of one caller on one work.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Hold {
    pub(crate) work: String,
    pub(crate) number: u64,
    actor: Option<String>,
    session: Option<String>,
}

/// A work as the server last gave it to its holder.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Copy {
    /// RFC 3339.
    pub(crate) at: String,
    pub(crate) work: WorkReport,
}

/// The folder of one repository of one server.
#[derive(Debug, Clone)]
pub(crate) struct Shelf {
    dir: PathBuf,
}

fn ulid() -> String {
    ulid::Ulid::new().to_string().to_ascii_lowercase()
}

/// Makes `dir` and what is missing above it, for the owner alone.
fn own_folder(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Writes the new file `path`, for the owner alone, to the disk.
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Puts the new file with `bytes` in the place of `path`.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let part = path.with_file_name(format!("{PART}{}", ulid()));
    let written = write_new(&part, bytes).and_then(|()| fs::rename(&part, path));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

/// Removes what a write that was cut off left in `kept` a day ago or longer: it may be a private text.
fn sweep(kept: &Path) {
    let parts = fs::read_dir(kept).into_iter().flatten().flatten();
    for part in parts.filter(|entry| entry.file_name().to_string_lossy().starts_with(PART)) {
        let age = part.metadata().and_then(|meta| meta.modified()).ok();
        if age
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > Duration::from_hours(24))
        {
            let _ = fs::remove_dir_all(part.path());
        }
    }
}

fn write_call(dir: &Path, call: &Call) -> io::Result<()> {
    replace(&dir.join(CALL), &serde_json::to_vec_pretty(call)?)
}

fn read_call(dir: &Path) -> Option<Call> {
    let call: Call = serde_json::from_slice(&fs::read(dir.join(CALL)).ok()?).ok()?;
    (call.schema == SCHEMA).then_some(call)
}

fn turn_of(dir: &Path) -> PathBuf {
    let (kept, name) = (dir.parent(), dir.file_name());
    let shelf = kept.and_then(Path::parent).unwrap_or(dir);
    shelf.join("turns").join(name.unwrap_or_default())
}

/// The turn on the kept call in `dir`; `None` when another process has it or the call is gone.
fn turn(dir: &Path) -> Option<Turn> {
    // not in the folder: one with an open file in it cannot be renamed everywhere
    let place = turn_of(dir);
    own_folder(place.parent()?).ok()?;
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(place).ok()?;
    file.try_lock().ok()?;
    Some(Turn(file))
}

impl Shelf {
    /// The folder of the repository at `address`; `None` when no directory takes it.
    pub(crate) fn of(address: &Address) -> Option<Shelf> {
        let whole = format!("{}\n{}", address.server, address.repository);
        let name = &crate::brief_approve::sha256_hex(whole.as_bytes())[..16];
        Some(Shelf {
            dir: super::pending::state("works")?.join(name),
        })
    }

    fn kept(&self) -> PathBuf {
        self.dir.join("kept")
    }

    /// The folders of the kept calls, oldest first.
    fn folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = fs::read_dir(self.kept())
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| !name.to_string_lossy().starts_with(PART))
            })
            .collect();
        folders.sort();
        folders
    }

    /// The kept calls, oldest first.
    pub(crate) fn all(&self) -> Vec<Shown> {
        self.folders()
            .into_iter()
            .filter_map(|dir| {
                let call = read_call(&dir)?;
                Some(Shown {
                    id: id_of(&dir, &call),
                    call,
                    dir,
                })
            })
            .collect()
    }

    /// Keeps a call before it is sent.
    ///
    /// # Errors
    /// When it cannot be written; then nothing of it is kept.
    pub(crate) fn keep(&self, request: &Request<'_>) -> io::Result<Entry> {
        let kept = self.kept();
        own_folder(&kept)?;
        sweep(&kept);
        let part = kept.join(format!("{PART}{}", ulid()));
        let made = (|| {
            own_folder(&part)?;
            let dir = kept.join(ulid());
            let turn = turn(&dir).ok_or_else(|| io::Error::other("no turn on a new folder"))?;
            let mut files = Vec::new();
            for (sent_as, file) in request.files {
                write_new(&part.join(file.argument()), file.bytes())?;
                files.push(Held {
                    argument: file.argument().to_string(),
                    sent_as: sent_as.clone(),
                });
            }
            let call = Call {
                schema: SCHEMA,
                operation: request.operation.to_string(),
                work: request.work.to_string(),
                at: request.at.clone(),
                key: request.key.to_string(),
                fingerprint: request.fingerprint.to_string(),
                document: request.document.clone(),
                files,
                who: request.who.clone(),
                output: request.output.to_string(),
                // a process that ends between this and the answer does not come back to say
                maybe_taken: true,
                refused: None,
            };
            write_call(&part, &call)?;
            fs::rename(&part, &dir)?;
            #[cfg(unix)]
            File::open(&kept)?.sync_all()?;
            Ok(Entry {
                dir,
                call,
                _turn: turn,
            })
        })();
        if made.is_err() {
            let _ = fs::remove_dir_all(&part);
        }
        made
    }

    fn holds(&self) -> impl Iterator<Item = (PathBuf, Hold)> + use<> {
        fs::read_dir(self.dir.join("held"))
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let hold = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
                Some((path, hold))
            })
    }

    /// The holds of `who` that this machine knows, on the work `given` names when it does: by its id or its short number.
    fn holds_of<'a>(
        &self,
        who: &'a Who,
        given: Option<&'a str>,
    ) -> impl Iterator<Item = (PathBuf, Hold)> + use<'a> {
        self.holds().filter(move |(_, hold)| {
            (&hold.actor, &hold.session) == (&who.actor, &who.session)
                && given.is_none_or(|given| is_named(&hold.work, given))
        })
    }

    pub(crate) fn hold(&self, who: &Who, given: &str) -> Option<Hold> {
        self.holds_of(who, Some(given)).map(|(_, hold)| hold).next()
    }

    /// Remembers the number of the hold `who` has on `work`.
    pub(crate) fn remember(&self, who: &Who, work: &str, number: u64) {
        let hold = Hold {
            work: work.to_string(),
            number,
            actor: who.actor.clone(),
            session: who.session.clone(),
        };
        let caller = who.digest();
        let folder = self.dir.join("held");
        // without it a draft that is sent late is judged by who holds the work, and not by the number too
        let _ = own_folder(&folder).and_then(|()| {
            replace(
                &folder.join(format!("{work}.{caller}.json")),
                &serde_json::to_vec(&hold)?,
            )
        });
    }

    /// Remembers that the server took the draft `entry` of `work`: an older one of the same caller comes too late.
    pub(crate) fn saved(&self, entry: &Entry, work: &str) {
        let folder = self.dir.join("saved");
        let place = folder.join(format!("{work}.{}", entry.call.who.digest()));
        let name = name_of(&entry.dir);
        if fs::read_to_string(&place).is_ok_and(|last| last > name) {
            return;
        }
        let _ = own_folder(&folder).and_then(|()| replace(&place, name.as_bytes()));
    }

    /// Whether the server took a newer draft of the same caller and work than the kept draft `shown`.
    pub(crate) fn is_outdated(&self, shown: &Shown) -> bool {
        let caller = shown.call.who.digest();
        !shown.call.is_opening()
            && fs::read_dir(self.dir.join("saved"))
                .into_iter()
                .flatten()
                .flatten()
                .any(|entry| {
                    let place = entry.file_name().to_string_lossy().into_owned();
                    place
                        .split_once('.')
                        .is_some_and(|(work, of)| of == caller && is_named(work, &shown.call.work))
                        && fs::read_to_string(entry.path()).is_ok_and(|last| last > shown.name())
                })
    }

    /// Keeps `warning` until the next call of `who`.
    pub(crate) fn tell(&self, who: &Who, warning: &Warning) {
        let folder = self.dir.join("told").join(who.digest());
        // `works list --mine` shows a refused call all the same
        let _ = own_folder(&folder).and_then(|()| {
            replace(
                &folder.join(format!("{}.json", ulid())),
                &serde_json::to_vec(warning)?,
            )
        });
    }

    /// What `who` has not been told yet, which is forgotten here.
    pub(crate) fn told(&self, who: &Who) -> Vec<Warning> {
        let mut files: Vec<PathBuf> = fs::read_dir(self.dir.join("told").join(who.digest()))
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|kind| kind == "json"))
            .collect();
        files.sort();
        files
            .into_iter()
            .filter_map(|file| {
                let warning = serde_json::from_slice(&fs::read(&file).ok()?).ok();
                fs::remove_file(file).ok()?;
                warning
            })
            .collect()
    }

    /// Forgets the holds of `who` and the copies of those works, on `given` alone when that is named.
    pub(crate) fn forget(&self, who: &Who, given: Option<&str>) {
        for (path, hold) in self.holds_of(who, given) {
            let _ = fs::remove_file(self.copy_place(who, &hold.work));
            let _ = fs::remove_file(path);
        }
    }

    fn copy_place(&self, who: &Who, work: &str) -> PathBuf {
        let name = format!("{work}.{}.json", who.digest());
        self.dir.join("copies").join(name)
    }

    /// Keeps `copy` for `who`, who holds the work, in the place of the one before.
    pub(crate) fn keep_copy(&self, who: &Who, copy: &Copy) {
        let place = self.copy_place(who, &copy.work.work.id);
        // without it the work cannot be read while the server is away, and nothing else changes
        let _ = own_folder(&self.dir.join("copies"))
            .and_then(|()| replace(&place, &serde_json::to_vec(copy)?));
    }

    /// The copy `who` has of the work `given` names.
    pub(crate) fn copy(&self, who: &Who, given: &str) -> Option<Copy> {
        self.holds_of(who, None).find_map(|(_, hold)| {
            let place = self.copy_place(who, &hold.work);
            let copy: Copy = serde_json::from_slice(&fs::read(place).ok()?).ok()?;
            let is_it =
                is_named(&hold.work, given) || copy.work.former_ids.iter().any(|id| id == given);
            is_it.then_some(copy)
        })
    }
}

/// Whether `given` names the work `id`, whole or by its short number.
pub(crate) fn is_named(id: &str, given: &str) -> bool {
    let short = given.to_ascii_lowercase();
    id == given
        || (short.len() >= 8
            && short.bytes().all(|b| b.is_ascii_hexdigit())
            && crate::short::of_id(id).starts_with(&short))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request<'a>(
        files: &'a BTreeMap<String, Upload>,
        document: &'a Map<String, Value>,
        who: &'a Who,
        work: &'a str,
    ) -> Request<'a> {
        Request {
            operation: "works.save",
            work,
            at: "2026-12-25T10:00:00Z".to_string(),
            key: "k",
            fingerprint: "f",
            document,
            files,
            who,
            output: "json",
        }
    }

    #[test]
    fn a_kept_call_has_its_files_beside_it_and_one_process_at_a_time_works_on_it() {
        let dir = tempfile::tempdir().expect("a directory");
        let shelf = Shelf {
            dir: dir.path().join("works/one"),
        };
        let upload = Upload::new(
            "notes/draft.md".into(),
            "file".into(),
            b"as far as it is".to_vec(),
        );
        let files = BTreeMap::from([("notes/draft.md".to_string(), upload)]);
        let document = Map::from_iter([("file".to_string(), Value::from("notes/draft.md"))]);
        let who = Who::default();
        let first = shelf
            .keep(&request(&files, &document, &who, "w1"))
            .expect("kept");
        let place = first.file("file");
        assert_eq!(fs::read(&place).expect("the draft"), b"as far as it is");
        assert_eq!(
            first.document_here()["file"],
            Value::from(place.display().to_string())
        );
        let all = shelf.all();
        assert_eq!(all.len(), 1);
        assert!(all[0].take().is_none(), "another one has it");
        drop(first);
        // what a write that was cut off leaves is no call
        fs::create_dir(shelf.kept().join(format!("{PART}x"))).expect("a folder");
        let taken = all[0].take().expect("it is free");
        assert_eq!(taken.files().expect("the files").len(), 1);
        taken.remove();
        assert!(shelf.all().is_empty());
        assert!(all[0].take().is_none(), "it is gone");
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_may_read_what_is_kept() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().expect("a directory");
        let root = dir.path().join("works");
        let shelf = Shelf {
            dir: root.join("one"),
        };
        let upload = Upload::new("d".into(), "file".into(), b"private".to_vec());
        let files = BTreeMap::from([("d".to_string(), upload)]);
        let (document, who) = (Map::new(), Who::default());
        let kept = shelf.keep(&request(&files, &document, &who, "w1"));
        shelf.remember(&who, "w1", 3);
        drop(kept.expect("kept"));
        let mut folders = vec![root];
        let mut seen = 0;
        while let Some(folder) = folders.pop() {
            for path in fs::read_dir(&folder)
                .expect("a folder")
                .map(|entry| entry.expect("an entry").path())
                .chain([folder.clone()])
            {
                let mode = fs::metadata(&path).expect("there").permissions().mode() & 0o777;
                let expected = if path.is_dir() { 0o700 } else { 0o600 };
                assert_eq!(mode, expected, "{}", path.display());
                seen += 1;
                if path.is_dir() && path != folder {
                    folders.push(path);
                }
            }
        }
        assert!(seen > 6, "{seen}");
    }

    #[test]
    fn a_hold_is_found_by_the_id_and_the_short_number_for_its_caller_alone() {
        let dir = tempfile::tempdir().expect("a directory");
        let shelf = Shelf {
            dir: dir.path().to_path_buf(),
        };
        let who = |session: &str| Who {
            actor: Some("ada".into()),
            session: Some(session.into()),
            role: None,
        };
        let work = "2dn35jjrrx68d4frvp8v88c9z5";
        shelf.remember(&who("s1"), work, 1);
        shelf.remember(&who("s1"), work, 4);
        let short = crate::short::of_id(work);
        for given in [work, &short] {
            assert_eq!(
                shelf.hold(&who("s1"), given).map(|hold| hold.number),
                Some(4)
            );
        }
        assert!(shelf.hold(&who("s2"), work).is_none());
        assert!(shelf.hold(&who("s1"), "another").is_none());
        shelf.forget(&who("s1"), Some(&short));
        assert!(shelf.hold(&who("s1"), work).is_none());
    }
}
