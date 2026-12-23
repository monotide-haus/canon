//! The journal of a copy while canon changes it: what [`recover`] needs to take back the files of a command that was
//! stopped (a kill, a power cut) before its records reached the server. Without it those files would pass for hand edits,
//! and the command run again would find its record "already there" and answer ok for a record the server does not hold.
//!
//! It lies in the copy's own git directory (`.canon/.git/canon-write/`), so it is this work tree's alone. It is on the disk
//! before the copy moves or a child starts, and goes when the copy is as the command means to leave it.
//!
//! No process id is compared: the command that opens a journal holds the repository write lock until it ends, and the
//! system gives that lock back however it ends. So a journal found by the holder of the lock belongs to a command that is
//! gone. Its child may still be writing: each child holds [`LOCK`] from before its first write to its end and starts only
//! while its journal is there ([`join`]), and [`recover`] takes that lock first.
//!
//! What is canon's is told by bytes: a file that is what a commit canon put there gives it, or what the journal says the
//! command wrote, is taken back. Any other file was changed by hand since, and stays. When the command was stopped while its
//! child was writing, nobody noted what the child wrote: such a file is taken back too, and kept under `canon-set-aside/`
//! beside the journal, so no byte is lost. Every step can be repeated, and the journal goes last, so a restore that is
//! stopped is done again.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use canon_store::file_lock::{FileLock, FileLockError};
use serde::{Deserialize, Serialize};

use super::copy::Copy;
use crate::brief_approve::sha256_hex;
use crate::cli_error::{failed, refused, CliError};

const FOLDER: &str = ".git/canon-write";
const STATE: &str = "state.json";
const LOCK: &str = ".git/canon-write.lock";
const SET_ASIDE: &str = ".git/canon-set-aside";

/// The variable that tells a child which journal it writes under.
pub const ENV: &str = "CANON_REMOTE_JOURNAL";

/// How long a restore waits for the child of the stopped command to end.
const CHILD_WAIT: Duration = Duration::from_secs(30);

/// Files by path, each with the digest of its bytes (`None`: it is not there).
type Files<P> = BTreeMap<P, Option<String>>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    id: String,
    /// The branch and the commit the copy had checked out before the command.
    branch: String,
    commit: String,
    /// The commits whose files canon put, or was about to put, into the work tree.
    commits: BTreeSet<String>,
    /// The hand edits before the command; their bytes are in [`FOLDER`], named by digest.
    drafts: Files<String>,
    /// The same for the spec files outside `.canon/`: all of them, whoever wrote them.
    specs: Files<PathBuf>,
    /// The idempotency receipts before the command: `None` for a command that writes no record.
    receipts: Option<BTreeSet<PathBuf>>,
    /// A child was started and what it wrote is not noted yet.
    running: bool,
    /// What the child wrote.
    wrote: Files<String>,
    wrote_specs: Files<PathBuf>,
}

#[derive(Debug)]
struct Journal {
    copy: Copy,
    state: State,
    /// Something of the command could not be taken back: the journal stays for the next command.
    keep: bool,
}

static OPEN: Mutex<Option<Journal>> = Mutex::new(None);
/// The lock of this process as a child, held to its end.
static JOINED: Mutex<Option<FileLock>> = Mutex::new(None);

fn cannot(what: &str, error: &dyn std::fmt::Display) -> CliError {
    failed("WRITE_FAILED", format!("cannot {what}: {error}"))
}

fn digest_of(file: &Path) -> Option<String> {
    std::fs::read(file).ok().map(|bytes| sha256_hex(&bytes))
}

/// Write `bytes` to `file` and to the disk, whole or not at all.
fn write_durably(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let next = file.with_extension("next");
    let mut out = std::fs::File::create(&next)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    std::fs::rename(&next, file)?;
    #[cfg(unix)]
    if let Some(folder) = file.parent() {
        std::fs::File::open(folder)?.sync_all()?;
    }
    Ok(())
}

impl Journal {
    fn folder(copy: &Copy) -> PathBuf {
        copy.dir.join(FOLDER)
    }

    /// Keep the bytes of the `held` files and return their digests.
    fn hold<P: Ord + Clone>(
        copy: &Copy,
        held: &BTreeMap<P, Option<Vec<u8>>>,
    ) -> Result<Files<P>, CliError> {
        let mut files = BTreeMap::new();
        for (path, bytes) in held {
            let digest = bytes.as_deref().map(sha256_hex);
            if let (Some(digest), Some(bytes)) = (&digest, bytes) {
                write_durably(&Journal::folder(copy).join(digest), bytes)
                    .map_err(|e| cannot("note the hand edits before the command", &e))?;
            }
            files.insert(path.clone(), digest);
        }
        Ok(files)
    }

    fn save(&self) -> Result<(), CliError> {
        let text = serde_json::to_vec(&self.state).map_err(|e| cannot("note the command", &e))?;
        write_durably(&Journal::folder(&self.copy).join(STATE), &text)
            .map_err(|e| cannot("note the command before it writes", &e))
    }
}

/// Remove the journal of `copy`: its state first, so that what is left of it says nothing.
fn remove(copy: &Copy) {
    let folder = Journal::folder(copy);
    let _ = std::fs::remove_file(folder.join(STATE));
    let _ = std::fs::remove_dir_all(folder);
}

/// Open the journal before the copy moves to `target`: the caller holds the repository write lock. `drafts` are the hand
/// edits with their bytes. Nothing for a copy that has nothing checked out: nobody has edited it.
///
/// # Errors
/// `WRITE_FAILED`: without a journal the command does not start.
pub fn begin(
    copy: &Copy,
    target: &str,
    drafts: &BTreeMap<String, Option<Vec<u8>>>,
) -> Result<(), CliError> {
    let (Some(branch), Some(commit)) = (copy.branch(), copy.head()) else {
        return Ok(());
    };
    std::fs::create_dir_all(Journal::folder(copy))
        .map_err(|e| cannot("note the command before it writes", &e))?;
    let journal = Journal {
        copy: copy.clone(),
        state: State {
            id: ulid::Ulid::new().to_string(),
            branch,
            commits: BTreeSet::from([commit.clone(), target.to_string()]),
            commit,
            drafts: Journal::hold(copy, drafts)?,
            ..State::default()
        },
        keep: false,
    };
    journal.save()?;
    *OPEN.lock().expect("the journal is not poisoned") = Some(journal);
    Ok(())
}

/// Note `change` in the open journal, if one is open.
fn note(change: impl FnOnce(&mut State)) -> Result<(), CliError> {
    match OPEN.lock().expect("the journal is not poisoned").as_mut() {
        Some(journal) => {
            change(&mut journal.state);
            journal.save()
        }
        None => Ok(()),
    }
}

/// The command writes records: note what it may change beside the copy, the spec files outside `.canon/` with their bytes
/// and the receipts.
///
/// # Errors
/// `WRITE_FAILED`.
pub fn beside(
    copy: &Copy,
    specs: &BTreeMap<PathBuf, Vec<u8>>,
    receipts: &BTreeSet<PathBuf>,
) -> Result<(), CliError> {
    let held = specs
        .iter()
        .map(|(path, bytes)| (path.clone(), Some(bytes.clone())))
        .collect();
    let specs = Journal::hold(copy, &held)?;
    note(|state| {
        state.specs = specs;
        state.receipts = Some(receipts.clone());
    })
}

/// The files of `commit` are about to be put into the work tree.
///
/// # Errors
/// `WRITE_FAILED`.
pub fn brings(commit: &str) -> Result<(), CliError> {
    note(|state| {
        state.commits.insert(commit.to_string());
    })
}

/// A child is about to write.
///
/// # Errors
/// `WRITE_FAILED`: the child is not started.
pub fn runs() -> Result<(), CliError> {
    note(|state| {
        state.running = true;
        state.wrote.clear();
        state.wrote_specs.clear();
    })
}

/// The child has ended and changed `paths` of the copy and the spec files `specs` outside it.
///
/// # Errors
/// `WRITE_FAILED`.
pub fn wrote(copy: &Copy, paths: &[String], specs: &[PathBuf]) -> Result<(), CliError> {
    note(|state| {
        state.running = false;
        state.wrote = paths
            .iter()
            .map(|path| (path.clone(), digest_of(&copy.dir.join(path))))
            .collect();
        state.wrote_specs = specs
            .iter()
            .map(|file| (file.clone(), digest_of(file)))
            .collect();
    })
}

/// Something of the command could not be taken back: the next command does it.
pub fn keep() {
    if let Some(journal) = OPEN.lock().expect("the journal is not poisoned").as_mut() {
        journal.keep = true;
    }
}

/// The copy is as the command means to leave it.
pub fn end() {
    let journal = OPEN.lock().expect("the journal is not poisoned").take();
    if let Some(journal) = journal.filter(|journal| !journal.keep) {
        remove(&journal.copy);
    }
}

/// The id of the open journal, for the children that write under it.
pub fn id() -> Option<String> {
    OPEN.lock()
        .expect("the journal is not poisoned")
        .as_ref()
        .map(|journal| journal.state.id.clone())
}

/// Whether `copy` has a journal: one of a command at work, or of one that was stopped.
pub fn is_there(copy: &Copy) -> bool {
    Journal::folder(copy).join(STATE).is_file()
}

fn state_of(copy: &Copy) -> Option<State> {
    serde_json::from_slice(&std::fs::read(Journal::folder(copy).join(STATE)).ok()?).ok()
}

/// A child that makes the files of a records write, before it writes: it holds [`LOCK`] to its end, and does not start when
/// its parent was stopped and the next command has taken its journal away.
///
/// # Errors
/// `REPO_LOCK_UNAVAILABLE`.
pub fn join(root: &Path) -> Result<(), CliError> {
    let Ok(id) = std::env::var(ENV) else {
        return Ok(());
    };
    let copy = Copy::new(root, None);
    let lock = FileLock::acquire(&copy.dir.join(LOCK), CHILD_WAIT).map_err(|error| {
        refused(
            "REPO_LOCK_UNAVAILABLE",
            format!("this process cannot write for its canon command: {error}"),
        )
    })?;
    if state_of(&copy).is_none_or(|state| state.id != id) {
        return Err(refused(
            "REPO_LOCK_UNAVAILABLE",
            "the canon command this process writes for has ended",
        ));
    }
    *JOINED.lock().expect("the lock guard is not poisoned") = Some(lock);
    Ok(())
}

/// Lets the lock [`join`] took go: each element of a batch joins the command it writes for anew.
pub(crate) fn leave() {
    JOINED
        .lock()
        .expect("the lock guard is not poisoned")
        .take();
}

/// The blob ids `commit` gives its paths.
fn blobs(copy: &Copy, commit: &str) -> Result<BTreeMap<String, String>, CliError> {
    let output = copy
        .git()
        .args(["ls-tree", "-r", "-z", commit])
        .tree_listing()
        .run()
        .map_err(|e| cannot("read the records of a stopped command", &e))?;
    Ok(super::copy::names(&output.stdout)
        .iter()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(meta, path)| Some((path.to_string(), meta.split(' ').nth(2)?.to_string())))
        .collect())
}

/// What a restore does with one file.
#[derive(Debug, PartialEq, Eq)]
enum Fate {
    /// It is as it was, or was changed by hand since.
    Stays,
    /// Canon's: as it was before the command.
    Back,
    /// Nobody noted whose it is: kept aside, then as before the command.
    Aside,
}

/// The fate of a file whose bytes are `now`: `before` what the journal holds for it (`None`: it was no hand edit), `ours`
/// whether the bytes are canon's.
fn fate(now: Option<&String>, before: Option<&Option<String>>, ours: bool, running: bool) -> Fate {
    if before.is_some_and(|before| before.as_ref() == now) {
        Fate::Stays
    } else if ours || (running && now.is_none()) {
        Fate::Back
    } else if running {
        Fate::Aside
    } else {
        Fate::Stays
    }
}

/// Take back what a stopped command left in `copy`, the caller holding the repository write lock. The folder of what was
/// kept aside, when something was.
///
/// # Errors
/// `REPO_LOCK_UNAVAILABLE` while a child of the stopped command still writes; `WRITE_FAILED`, the journal staying for the
/// next command.
pub fn recover(copy: &Copy) -> Result<Option<PathBuf>, CliError> {
    recover_within(copy, CHILD_WAIT)
}

fn recover_within(copy: &Copy, wait: Duration) -> Result<Option<PathBuf>, CliError> {
    let _lock =
        match FileLock::acquire(&copy.dir.join(LOCK), wait) {
            Ok(lock) => lock,
            Err(FileLockError::Busy(_)) => return Err(refused(
                "REPO_LOCK_UNAVAILABLE",
                "a canon command of this folder was stopped and its last process is still writing",
            )
            .hint(atip::Hint::text("run the command again in a moment"))),
            Err(FileLockError::Io(error)) => {
                return Err(cannot("restore the copy after a stopped command", &error))
            }
        };
    let state = state_of(copy).ok_or_else(|| {
        failed(
            "WRITE_FAILED",
            format!(
                "the note a stopped command left in {} cannot be read, so its files cannot be told from yours",
                Journal::folder(copy).display()
            ),
        )
        .hint(atip::Hint::text(
            "check `git -C .canon status`, undo what is not yours, then remove that folder",
        ))
    })?;
    let failed_to =
        |e: &dyn std::fmt::Display| cannot("restore the copy after a stopped command", e);
    let folder = Journal::folder(copy);
    let aside = copy.dir.join(SET_ASIDE).join(&state.id);
    let mut kept_aside = false;
    let mut set_aside = |file: &Path, name: &Path| -> Result<(), CliError> {
        let to = aside.join(name);
        std::fs::create_dir_all(to.parent().unwrap_or(&aside)).map_err(|e| failed_to(&e))?;
        std::fs::copy(file, &to).map_err(|e| failed_to(&e))?;
        kept_aside = true;
        Ok(())
    };
    let put = |file: &Path, digest: Option<&String>| -> Result<(), CliError> {
        let done = match digest {
            Some(digest) => std::fs::read(folder.join(digest)).and_then(|bytes| {
                std::fs::create_dir_all(file.parent().unwrap_or(&copy.dir))?;
                std::fs::write(file, bytes)
            }),
            None => match std::fs::remove_file(file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        };
        done.map_err(|e| failed_to(&e))
    };

    // the branch and the index as they were; a git call of the stopped command may have left its lock behind
    clear_index_lock(copy);
    copy.point(&state.branch, &state.commit)?;
    copy.git()
        .args(["read-tree", &state.commit])
        .run()
        .map_err(|e| failed_to(&e))?;
    let home = blobs(copy, &state.commit)?;
    let mut brought = Vec::new();
    for commit in state
        .commits
        .iter()
        .filter(|commit| **commit != state.commit)
    {
        // a commit that never came to this clone put no file here
        if copy.rev(commit).is_some() {
            brought.push(blobs(copy, commit)?);
        }
    }

    let mut paths: BTreeSet<String> = copy.drafts()?.into_iter().map(|draft| draft.path).collect();
    paths.extend(state.drafts.keys().cloned());
    let mut from_index = Vec::new();
    for path in &paths {
        let file = copy.dir.join(path);
        let now = digest_of(&file);
        let blob = match &now {
            Some(_) => Some(
                copy.text(&["hash-object", "--", path])
                    .map_err(|e| failed_to(&e))?,
            ),
            None => None,
        };
        let ours = state.wrote.get(path) == Some(&now)
            || std::iter::once(&home)
                .chain(&brought)
                .any(|files| files.get(path) == blob.as_ref());
        let before = state.drafts.get(path);
        match fate(now.as_ref(), before, ours, state.running) {
            Fate::Stays => continue,
            Fate::Back => {}
            Fate::Aside => set_aside(&file, Path::new(path))?,
        }
        match before {
            Some(digest) => put(&file, digest.as_ref())?,
            None if home.contains_key(path) => from_index.push(path.as_str()),
            None => put(&file, None)?,
        }
    }
    if !from_index.is_empty() {
        let mut args = vec!["checkout-index", "-f", "--"];
        args.extend(from_index);
        copy.git().args(args).run().map_err(|e| failed_to(&e))?;
    }

    if let Some(receipts) = &state.receipts {
        let mut specs: BTreeSet<PathBuf> = super::write::product_specs(&copy.root)
            .into_keys()
            .collect();
        specs.extend(state.specs.keys().cloned());
        for file in &specs {
            let now = digest_of(file);
            // a spec file the journal does not hold was not there
            let before = state.specs.get(file).cloned().unwrap_or_default();
            let ours = state.wrote_specs.get(file) == Some(&now);
            match fate(now.as_ref(), Some(&before), ours, state.running) {
                Fate::Stays => continue,
                Fate::Back => {}
                Fate::Aside => {
                    let name = file.strip_prefix(&copy.root).unwrap_or(file);
                    let name: PathBuf = name
                        .components()
                        .filter(|part| matches!(part, std::path::Component::Normal(_)))
                        .collect();
                    set_aside(file, &Path::new("product").join(name))?;
                }
            }
            put(file, before.as_ref())?;
        }
        for receipt in super::write::receipts(&copy.root).difference(receipts) {
            put(receipt, None)?;
        }
    }
    remove(copy);
    Ok(kept_aside.then_some(aside))
}

/// Remove the index lock a killed git left, once a git that still runs has had time to finish: nobody else writes the copy.
fn clear_index_lock(copy: &Copy) {
    let lock = copy.dir.join(".git/index.lock");
    for _ in 0..20 {
        if !lock.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_file(lock);
}

#[cfg(test)]
mod tests {
    use canon_store::git::GitCall;

    use super::*;

    /// The tests of this module share the one open journal of the process.
    static ONE: Mutex<()> = Mutex::new(());

    fn copy_with(files: &[(&str, &str)]) -> (tempfile::TempDir, Copy) {
        let dir = tempfile::tempdir().expect("a repository");
        std::fs::create_dir_all(dir.path().join(".canon")).expect("the copy's folder");
        git(dir.path(), &["init", "-q", "-b", "main"]);
        let copy = Copy::new(dir.path(), None);
        commit(dir.path(), files);
        (dir, copy)
    }

    fn git(root: &Path, args: &[&str]) -> String {
        GitCall::new(&root.join(".canon"))
            .args(["-c", "user.name=t", "-c", "user.email=t@example.test"])
            .args(args)
            .run()
            .unwrap_or_else(|error| panic!("git {args:?}: {error}"))
            .stdout_trimmed()
    }

    fn commit(root: &Path, files: &[(&str, &str)]) -> String {
        for (path, text) in files {
            write(root, path, text);
        }
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "records"]);
        git(root, &["rev-parse", "HEAD"])
    }

    fn write(root: &Path, path: &str, text: &str) {
        let file = root.join(".canon").join(path);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("folders");
        std::fs::write(file, text).expect("a file");
    }

    fn read(root: &Path, path: &str) -> Option<String> {
        std::fs::read_to_string(root.join(".canon").join(path)).ok()
    }

    fn held(copy: &Copy) -> BTreeMap<String, Option<Vec<u8>>> {
        let paths: Vec<String> = copy
            .drafts()
            .expect("the status")
            .into_iter()
            .map(|draft| draft.path)
            .collect();
        copy.contents(&paths)
    }

    /// The process ends without a word: its journal stays on the disk.
    fn die() {
        OPEN.lock().expect("the journal").take();
    }

    /// remote.any-worktree.26: a command stopped while its child writes: what the child left goes, a hand edit it wrote over
    /// comes back, and every byte nobody noted is kept aside. A restore that is stopped is done again.
    #[test]
    fn remote_any_worktree_26_a_child_stopped_half_way_leaves_nothing_and_loses_nothing() {
        let _one = ONE.lock().expect("one at a time");
        let (dir, copy) = copy_with(&[("changes/a/brief.md", "brief\n"), ("policy.yaml", "p\n")]);
        let root = dir.path();
        write(root, "changes/a/brief.md", "brief\nmy line\n");
        write(root, "changes/a/notes.md", "my notes\n");
        let head = copy.head().expect("a commit");
        begin(&copy, &head, &held(&copy)).expect("the journal");
        beside(&copy, &BTreeMap::new(), &BTreeSet::new()).expect("the journal");
        runs().expect("the journal");
        write(root, "changes/a/brief.md", "brief\nmy line\nApproved\n");
        write(root, "ledger/kind=change_state/half.json", "{");
        die();

        // the child outlives its parent: the restore waits for it, and changes nothing before
        let child = FileLock::acquire(&copy.dir.join(LOCK), Duration::ZERO).expect("the child's");
        let early = recover_within(&copy, Duration::ZERO).expect_err("the child still writes");
        assert_eq!(early.code(), "REPO_LOCK_UNAVAILABLE");
        assert!(read(root, "ledger/kind=change_state/half.json").is_some());
        drop(child);

        let journal = copy.dir.join(FOLDER);
        let saved = dir.path().join("saved");
        let copy_files = |from: &Path, to: &Path| {
            std::fs::create_dir_all(to).expect("a folder");
            for entry in std::fs::read_dir(from).expect("the journal").flatten() {
                std::fs::copy(entry.path(), to.join(entry.file_name())).expect("a file");
            }
        };
        copy_files(&journal, &saved);
        let expect = |aside: Option<PathBuf>| {
            assert_eq!(
                read(root, "changes/a/brief.md").as_deref(),
                Some("brief\nmy line\n")
            );
            assert_eq!(
                read(root, "changes/a/notes.md").as_deref(),
                Some("my notes\n")
            );
            assert_eq!(read(root, "ledger/kind=change_state/half.json"), None);
            assert!(!is_there(&copy));
            aside
        };
        let aside = expect(recover(&copy).expect("a restore")).expect("a folder kept aside");
        let kept = |path: &str| std::fs::read_to_string(aside.join(path)).expect("kept aside");
        assert_eq!(kept("changes/a/brief.md"), "brief\nmy line\nApproved\n");
        assert_eq!(kept("ledger/kind=change_state/half.json"), "{");

        // stopped before the journal went, with one file not restored yet
        copy_files(&saved, &journal);
        write(root, "ledger/kind=change_state/half.json", "{");
        expect(recover(&copy).expect("the restore again"));
    }

    /// remote.any-worktree.27: a command stopped after its child ended, on another branch than the work tree's: the copy goes
    /// back to its own branch and hand edits, and a file edited by hand after the stop stays as it is.
    #[test]
    fn remote_any_worktree_27_a_hand_edit_made_after_the_stop_stays() {
        let _one = ONE.lock().expect("one at a time");
        let (dir, copy) = copy_with(&[("a.md", "a\n"), ("b.md", "b\n")]);
        let root = dir.path();
        let home = copy.head().expect("a commit");
        git(root, &["checkout", "-q", "-b", "other"]);
        let other = commit(root, &[("a.md", "theirs\n"), ("only-other.md", "theirs\n")]);
        git(root, &["checkout", "-q", "main"]);
        // the same bytes as the other branch's: git counts it as that branch's file during the visit
        write(root, "a.md", "theirs\n");
        begin(&copy, &other, &held(&copy)).expect("the journal");
        copy.switch("other", &other).expect("the visit");
        beside(&copy, &BTreeMap::new(), &BTreeSet::new()).expect("the journal");
        runs().expect("the journal");
        write(root, "ledger/new.json", "{}");
        write(root, "ledger/second.json", "{}");
        wrote(
            &copy,
            &["ledger/new.json".into(), "ledger/second.json".into()],
            &[],
        )
        .expect("the journal");
        die();
        write(root, "b.md", "b, edited after the stop\n");
        write(root, "ledger/second.json", "{\"by\":\"hand\"}");

        assert_eq!(recover(&copy).expect("a restore"), None);
        assert_eq!(copy.branch().as_deref(), Some("main"));
        assert_eq!(copy.head().as_deref(), Some(home.as_str()));
        assert_eq!(read(root, "a.md").as_deref(), Some("theirs\n"));
        assert_eq!(
            read(root, "b.md").as_deref(),
            Some("b, edited after the stop\n")
        );
        assert_eq!(read(root, "only-other.md"), None);
        assert_eq!(read(root, "ledger/new.json"), None);
        assert_eq!(
            read(root, "ledger/second.json").as_deref(),
            Some("{\"by\":\"hand\"}")
        );
    }
}
