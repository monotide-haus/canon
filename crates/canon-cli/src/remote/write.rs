//! One records write in remote mode: under the repository write lock, the copy is made ready ([`super::access`]), the
//! command runs in a child process that writes its files into `.canon/` as in local mode, and the files it changed become
//! one commit built in a scratch index (the copy's own index is not used) on the records the command was judged on, and
//! are pushed. Only then is the child's answer printed, with the branch and the commit in it, so no answer names a record
//! the server does not hold.
//!
//! A push the server refuses because another write landed first is answered by [`super::works`]: when no record that arrived
//! since the judgement is about the same work, the same files go again on the new tip; otherwise the files are put back,
//! the copy moves to the new tip and the whole command (or batch) runs again from there ([`judged`]). Up to [`ATTEMPTS`]
//! pushes; a refusal by a protection rule is not tried again. When the push does not land, the copy is as it was before the
//! command. A draft is never in the commit.
//!
//! A push that ends without an answer is reported as unknown, and noted ([`Note`]) so that the same command run again
//! recognizes the workflow step it already recorded ([`already_recorded`]); every other write recognizes its own repeat.
//!
//! [`begin_for_call`], [`run_call`] are `main`'s, [`begin_for_batch`] and [`judged`] a batch's
//! ([`crate::input`]), [`judged_at`] the dashboard's.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Output, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use canon_model::remote::{Op, Trailers, LAYOUT};
use canon_model::{ChangeId, RecordKind, WorkflowEvent, WorkflowEventId};
use canon_store::git::{GitCall, GitError, ScratchIndex};
use canon_store::snapshot::Snapshot;
use serde_json::{json, Value};

use super::access::{go_home, product_commit, Access, Need};
use super::choose::Ask;
use super::copy::{refused_login, Copy};
use super::works::{files_at, File, Index, Works};
use super::{journal, Class};
use crate::cli_error::{failed, refused, CliError, CliErrorExt as _};

/// How many times a write is pushed before it stops with `RETRIES_EXHAUSTED`.
pub const ATTEMPTS: usize = 8;

/// What the copy held before the command ran, to tell what it wrote and to put it back.
#[derive(Debug, Default)]
struct Before {
    /// The drafts, with their bytes.
    drafts: BTreeMap<String, Option<Vec<u8>>>,
    /// The spec files outside `.canon/`, which a scenario write changes in the product tree.
    specs: BTreeMap<PathBuf, Vec<u8>>,
    /// The receipts of answered idempotency keys: one of an answer that is thrown away must not answer the next run.
    receipts: BTreeSet<PathBuf>,
}

/// An open write.
#[derive(Debug)]
struct Session {
    access: Access,
    command: String,
    json: bool,
    /// The changes and the event ids the command line names: a write is about them too.
    refers: BTreeSet<String>,
    before: Before,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// Where the last write landed, for the answer printed after it (a batch's).
static LANDED: Mutex<Option<Value>> = Mutex::new(None);

/// How a push ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pushed {
    Landed,
    /// Another commit landed first.
    Behind,
    /// A protection rule refused it.
    Protected(String),
    /// 401 or 403.
    Denied(String),
    /// The connection ended without an answer.
    Unconfirmed(String),
}

/// Push `commit` to `branch` of the server.
pub fn push(copy: &Copy, commit: &str, branch: &str) -> Pushed {
    match copy
        .git()
        .args([
            "push",
            "--quiet",
            "origin",
            &format!("{commit}:refs/heads/{branch}"),
        ])
        .run()
    {
        Ok(_) => Pushed::Landed,
        Err(error) => {
            let said = error.stderr_text();
            let lower = said.to_ascii_lowercase();
            if !error.is_exit() {
                Pushed::Unconfirmed(error.to_string())
            } else if (lower.contains("[rejected]")
                && (lower.contains("fetch first") || lower.contains("non-fast-forward")))
                || lower.contains("incorrect old value provided")
                || lower.contains("cannot lock ref")
                || lower.contains("reference already exists")
            {
                // the last three: another push moved or made the branch between git's read of it and the update
                Pushed::Behind
            } else if lower.contains("protected")
                || lower.contains("pre-receive hook declined")
                || lower.contains("not allowed to push")
                || lower.contains("[remote rejected]")
            {
                Pushed::Protected(said)
            } else if refused_login(&said) {
                Pushed::Denied(said)
            } else {
                Pushed::Unconfirmed(said)
            }
        }
    }
}

/// The error of a push that did not land; an unconfirmed one also leads `meta.next` with the steps that tell whether it did.
pub fn push_error(pushed: &Pushed, branch: &str) -> CliError {
    match pushed {
        Pushed::Protected(said) => failed(
            "REMOTE_PUSH_FAILED",
            format!("the server's protection of `{branch}` refused the records commit: {said}"),
        )
        .reason("PROTECTED"),
        Pushed::Denied(said) => failed(
            "REMOTE_PUSH_FAILED",
            format!("the server refused the credential for the push to `{branch}`: {said}"),
        )
        .reason("DENIED"),
        Pushed::Behind => failed(
            "REMOTE_PUSH_INCOMPLETE",
            format!("{ATTEMPTS} pushes to `{branch}` each found another commit landed first; nothing was recorded, so run the command again"),
        )
        .reason("RETRIES_EXHAUSTED"),
        Pushed::Unconfirmed(said) => {
            unconfirmed_next();
            failed("REMOTE_PUSH_INCOMPLETE", format!("the push to `{branch}` ended without an answer, so whether it landed is unknown: {said}")).reason("UNCONFIRMED")
        }
        Pushed::Landed => failed("INTERNAL", "a landed push reported as a failure"),
    }
}

/// The steps that follow `REMOTE_PUSH_INCOMPLETE` with `UNCONFIRMED` (round-3 F1, approved): `canon status` first (it
/// fetches within two seconds and shows the copy), then `remote.get`, then the same command again.
pub fn unconfirmed_next() {
    let steps = [
        (Some("canon status".to_string()), "see whether the records commit reached the server: status fetches the records and shows the copy"),
        (Some("canon remote get".to_string()), "see the copy's head and when it was fetched"),
        (crate::call::again(&[]), "run the command again: a repeat adds nothing twice"),
    ];
    for (command, why) in steps {
        // a batch is on no command line, so there is none to repeat
        let Some(command) = command else { continue };
        crate::json_out::prepend_next(crate::status::NextStep {
            command,
            why: why.to_string(),
            actor: crate::status::StepActor::Agent,
            role: None,
        });
    }
}

fn scratch(copy: &Copy) -> ScratchIndex {
    let git = copy.dir.join(".git");
    ScratchIndex::new(
        git.join(format!("canon-index-{}", std::process::id())),
        git.join("objects"),
        std::ffi::OsString::new(),
    )
}

fn mode(file: &Path) -> &'static str {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if std::fs::metadata(file).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0) {
            return "100755";
        }
    }
    let _ = file;
    "100644"
}

/// A commit on `parent` (and `others`) whose tree is `parent`'s with the work-tree files at `paths` (relative to
/// `.canon/`; a missing file removed) and the extra `entries` (`(mode, blob, path)`), with `message`. `None` when the tree
/// is `parent`'s and the commit has no other parent.
///
/// # Errors
/// `WRITE_FAILED` when git cannot write the objects.
pub fn commit_on(
    copy: &Copy,
    parent: &str,
    others: &[&str],
    paths: &[String],
    message: &str,
) -> Result<Option<String>, CliError> {
    let index = scratch(copy);
    let done = (|| -> Result<Option<String>, GitError> {
        copy.git()
            .scratch(&index)
            .args(["read-tree", parent])
            .run()?;
        let mut lines = String::new();
        let present: Vec<&String> = paths
            .iter()
            .filter(|path| copy.dir.join(path).is_file())
            .collect();
        if !present.is_empty() {
            let list: String = present.iter().map(|path| format!("{path}\n")).collect();
            let blobs = copy
                .git()
                .args(["hash-object", "-w", "--stdin-paths", "--no-filters"])
                .stdin(list.as_bytes())
                .run()?
                .stdout_trimmed();
            for (path, blob) in present.iter().zip(blobs.lines()) {
                lines.push_str(&format!("{} {blob}\t{path}\n", mode(&copy.dir.join(path))));
            }
        }
        for path in paths.iter().filter(|path| !copy.dir.join(path).is_file()) {
            lines.push_str(&format!("0 {}\t{path}\n", "0".repeat(40)));
        }
        if !lines.is_empty() {
            copy.git()
                .scratch(&index)
                .args(["update-index", "--index-info"])
                .stdin(lines.as_bytes())
                .run()?;
        }
        let tree = copy
            .git()
            .scratch(&index)
            .args(["write-tree"])
            .run()?
            .stdout_trimmed();
        if others.is_empty() && copy.tree(parent).as_deref() == Some(tree.as_str()) {
            return Ok(None);
        }
        let mut args = vec![
            "commit-tree".to_string(),
            tree,
            "-p".into(),
            parent.to_string(),
        ];
        for other in others {
            args.extend(["-p".to_string(), (*other).to_string()]);
        }
        args.extend(["-F".into(), "-".into()]);
        Ok(Some(
            copy.git()
                .args(&args)
                .stdin(message.as_bytes())
                .run()?
                .stdout_trimmed(),
        ))
    })();
    let _ = std::fs::remove_file(index.index_file());
    done.map_err(|e| {
        failed(
            "WRITE_FAILED",
            format!("cannot build the records commit: {e}"),
        )
    })
}

/// The commit on the server, and the tip it was built on.
#[derive(Debug, Clone)]
pub struct Landed {
    pub commit: String,
    pub parent: String,
}

/// How [`send`] ended without an error.
#[derive(Debug)]
pub enum Sent {
    Landed(Landed),
    /// The files are what the tip holds already.
    Same,
    /// Another commit landed first and the caller stopped the send; nothing of it is on the server.
    Stopped,
}

/// The tests' way into a write: a debug build runs the shell command `CANON_TEST_REMOTE_BEFORE_PUSH` names before each push
/// and the one of `CANON_TEST_REMOTE_AFTER_PUSH` after a push that landed, so a test makes a race or a kill happen instead of
/// waiting for it.
fn at_test(moment: &str) {
    #[cfg(debug_assertions)]
    if let Some(script) = std::env::var_os(moment) {
        let _ = std::process::Command::new("sh")
            .arg("-c")
            .arg(script)
            .env_remove(moment)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status();
    }
    #[cfg(not(debug_assertions))]
    let _ = moment;
}

/// Build the commit of `paths` on the tip of `branch` (or on `start` when the server has no such branch yet) and push it.
/// After a refusal because another commit landed first the server is fetched and `stop` asked with the new tip: `true` ends
/// the send, else the same files go again, until `tries` (counted over every send of one command) reaches [`ATTEMPTS`].
///
/// # Errors
/// `REMOTE_PUSH_FAILED`, `REMOTE_PUSH_INCOMPLETE`, `REMOTE_UNAVAILABLE` for a fetch between pushes, `WRITE_FAILED`.
#[expect(
    clippy::too_many_arguments,
    reason = "one records commit and what to do when another lands first"
)]
pub fn send(
    copy: &Copy,
    branch: &str,
    start: &str,
    others: &[&str],
    paths: &[String],
    message: &str,
    tries: &mut usize,
    mut stop: impl FnMut(&str) -> bool,
) -> Result<Sent, CliError> {
    let tip = || copy.remote_tip(branch).unwrap_or_else(|| start.to_string());
    let mut parent = tip();
    loop {
        let Some(commit) = commit_on(copy, &parent, others, paths, message)? else {
            return Ok(Sent::Same);
        };
        at_test("CANON_TEST_REMOTE_BEFORE_PUSH");
        let note = Note::write(copy, &commit, branch);
        match push(copy, &commit, branch) {
            Pushed::Landed => {
                at_test("CANON_TEST_REMOTE_AFTER_PUSH");
                note.until_answered();
                return Ok(Sent::Landed(Landed { commit, parent }));
            }
            Pushed::Behind => note.clear(),
            unknown @ Pushed::Unconfirmed(_) => return Err(push_error(&unknown, branch)),
            other => {
                note.clear();
                return Err(push_error(&other, branch));
            }
        }
        *tries += 1;
        if *tries >= ATTEMPTS {
            return Err(push_error(&Pushed::Behind, branch));
        }
        let jitter = u64::from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |time| time.subsec_nanos())
                % 400,
        );
        std::thread::sleep(Duration::from_millis(100 + jitter));
        copy.fetch(None)
            .map_err(|failure| failure.error(copy.origin().as_deref().unwrap_or_default()))?;
        parent = tip();
        if stop(&parent) {
            return Ok(Sent::Stopped);
        }
    }
}

/// How long a note of a push without an answer is kept: a command run again after it is a new one.
const NOTED: Duration = Duration::from_hours(24);

/// The note of a push whose answer the caller has not read: one file in the clone's git directory, which every work tree of
/// the clone shares, named by the commit and holding the branch. It is written before the push and goes when the command has
/// answered ([`answered`]), so a canon that is stopped in between leaves it.
struct Note(Option<PathBuf>);

/// The notes of the pushes that landed and are not answered yet.
static UNANSWERED: Mutex<Vec<Note>> = Mutex::new(Vec::new());

/// The command has answered: a repeat of it from now on is a new one.
pub fn answered() {
    for note in UNANSWERED
        .lock()
        .expect("the notes are not poisoned")
        .drain(..)
    {
        note.clear();
    }
}

impl Note {
    fn dir(copy: &Copy) -> Option<PathBuf> {
        GitCall::new(&copy.root)
            .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .run()
            .ok()
            .map(|output| PathBuf::from(output.stdout_trimmed()).join("canon-unconfirmed"))
    }

    /// A note that cannot be written costs only the recognition of the repeat, so the push goes on.
    fn write(copy: &Copy, commit: &str, branch: &str) -> Note {
        Note(Note::dir(copy).and_then(|dir| {
            std::fs::create_dir_all(&dir).ok()?;
            let file = dir.join(commit);
            std::fs::write(&file, branch).ok().map(|()| file)
        }))
    }

    fn clear(self) {
        if let Some(file) = self.0 {
            let _ = std::fs::remove_file(file);
        }
    }

    fn until_answered(self) {
        UNANSWERED
            .lock()
            .expect("the notes are not poisoned")
            .push(self);
    }

    /// The commits of pushes to `branch` without an answer that did land.
    fn landed(copy: &Copy, branch: &str) -> Vec<String> {
        let Some(entries) = Note::dir(copy).and_then(|dir| std::fs::read_dir(dir).ok()) else {
            return Vec::new();
        };
        let mut landed = Vec::new();
        for entry in entries.flatten() {
            let old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > NOTED));
            if old {
                let _ = std::fs::remove_file(entry.path());
                continue;
            }
            let commit = entry.file_name().to_string_lossy().into_owned();
            let ours = std::fs::read_to_string(entry.path()).is_ok_and(|held| held == branch);
            let tip = format!("refs/remotes/origin/{branch}");
            if ours
                && copy
                    .text(&["merge-base", "--is-ancestor", &commit, &tip])
                    .is_ok()
            {
                landed.push(commit);
            }
        }
        landed
    }
}

/// The variable a records write gives its children: the workflow events of its pushes without an answer that did land.
const LOST_ENV: &str = "CANON_REMOTE_LOST_EVENTS";

/// The ids of the workflow events the commits of pushes without an answer added to `branch`.
fn lost_events(copy: &Copy, branch: &str) -> Result<String, CliError> {
    let mut ids = Vec::new();
    for commit in Note::landed(copy, branch) {
        let paths: Vec<String> = copy
            .changed(&format!("{commit}^"), &commit)?
            .into_iter()
            .filter(|path| path.starts_with("ledger/kind=workflow_event/"))
            .collect();
        ids.extend(
            files_at(copy, &commit, &paths)
                .into_iter()
                .filter_map(|file| {
                    let body: Value = serde_json::from_slice(&file.bytes?).ok()?;
                    Some(body["event_id"].as_str()?.to_string())
                }),
        );
    }
    Ok(ids.join(","))
}

/// The event `event` repeats, when an earlier run of the same command recorded it and its push ended without an answer: the
/// last of `events` about the same step (or judgement, or waived trigger), equal in everything but its identity, its time and the note of advisory mode, which only a first write earns.
pub fn already_recorded(events: &[WorkflowEvent], event: &WorkflowEvent) -> Option<WorkflowEvent> {
    let lost = std::env::var(LOST_ENV).ok()?;
    let said = |event: &WorkflowEvent| {
        let mut body = serde_json::to_value(event).unwrap_or_default();
        if let Some(body) = body.as_object_mut() {
            for key in ["advisory", "at", "digest", "event_id", "seq"] {
                body.remove(key);
            }
        }
        body
    };
    let last = events.iter().rev().find(|earlier| {
        (&earlier.workflow, &earlier.step, &earlier.waived_trigger)
            == (&event.workflow, &event.step, &event.waived_trigger)
    })?;
    let id = last.event_id.to_string();
    (lost.split(',').any(|lost| lost == id) && said(last) == said(event)).then(|| last.clone())
}

/// After a push of `landed` from a copy at `base`: the branch, the index and the work tree at the commit, the drafts
/// kept, and the files another write changed in between brought in.
pub fn advance(copy: &Copy, branch: &str, base: &str, landed: &Landed, drafts: &[String]) {
    // the records are on the server: a note that cannot be written must not turn the answer into a failure
    let _ = journal::brings(&landed.commit);
    let _ = copy
        .git()
        .args([
            "update-ref",
            &format!("refs/heads/{branch}"),
            &landed.commit,
        ])
        .run();
    let _ = copy
        .git()
        .args(["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")])
        .run();
    let _ = copy.git().args(["read-tree", &landed.commit]).run();
    if landed.parent != base {
        let theirs: Vec<String> = copy
            .changed(base, &landed.parent)
            .unwrap_or_else(|_| copy.files(&landed.commit))
            .into_iter()
            .filter(|path| !drafts.contains(path))
            .collect();
        let held: BTreeSet<String> = copy.files(&landed.commit).into_iter().collect();
        let (present, gone): (Vec<String>, Vec<String>) =
            theirs.into_iter().partition(|path| held.contains(path));
        if !present.is_empty() {
            let mut args = vec!["checkout-index", "-f", "--"];
            args.extend(present.iter().map(String::as_str));
            let _ = copy.git().args(args).run();
        }
        for path in gone {
            let _ = std::fs::remove_file(copy.dir.join(path));
        }
    }
}

/// The trailers of a records commit of `op` for the product at `root` on `branch`: its product commit is the work tree's
/// when that has the branch's code, else the branch's newest.
pub fn trailers(root: &Path, branch: &str, default: &str, op: Op) -> Trailers {
    Trailers {
        product_rev: product_commit(root, branch, default).unwrap_or_default(),
        product_branch: branch.to_string(),
        op,
        land: None,
        layout: LAYOUT,
    }
}

/// The leaf `parsed` names: its command words, joined and apart, and its own matches.
fn leaf_of(parsed: &clap::ArgMatches) -> (String, &clap::ArgMatches, Vec<&str>) {
    let mut names = Vec::new();
    let mut leaf = parsed;
    while let Some((name, sub)) = leaf.subcommand() {
        names.push(name);
        leaf = sub;
    }
    (names.join(" "), leaf, names)
}

fn flag(leaf: &clap::ArgMatches, name: &str) -> bool {
    leaf.try_get_one::<bool>(name)
        .ok()
        .flatten()
        .copied()
        .unwrap_or(false)
}

/// The leaves that do their own remote work or read nothing of the copy.
const NO_COPY: &[&str] = &[
    "completion",
    "remote archive",
    "remote check",
    "remote disable",
    "remote enable",
    "remote exchange",
    "remote get",
    "remote land",
    "remote login",
    "remote logout",
    "remote publish",
    "remote sync",
    "init",
    "skills-install",
];

/// The records write with a run that never ends (`--watch`), which remote mode refuses.
const WATCHES: &str = "ingest-records";

/// The reads someone decides on: they wait for the server's current records, or refuse.
const DECIDES: &[&str] = &["briefs get"];

/// What a read of the records can be refused with in remote mode before it runs: the progress database's earlier name,
/// the product repository, the credential, the product tree, the copy and the server.
const READ_CODES: &[&str] = &[
    "AUTHENTICATION_REQUIRED",
    "OWNER_DENIED",
    "REMOTE_CREDENTIAL_EXPIRED",
    "REMOTE_CREDENTIAL_REQUIRED",
    "REMOTE_DENIED",
    "REMOTE_DRAFT_CONFLICT",
    "REMOTE_FORGE_UNSUPPORTED",
    "REMOTE_LAYOUT_UNSUPPORTED",
    "REMOTE_SERVER_UNSUPPORTED",
    "REMOTE_TREE_CONFLICT",
    "REMOTE_UNAVAILABLE",
    "REMOTE_WORKTREE_CONFLICT",
    "REPOSITORY_NOT_FOUND",
    "REPO_UNAVAILABLE",
    "STORAGE_FILE_CONFLICT",
    "STORAGE_MIGRATION_REQUIRED",
    "UPSTREAM_UNAVAILABLE",
];

/// What a read that settles on a branch or decides adds: no branch, or several, and the lock of the work tree.
const SETTLE_CODES: &[&str] = &[
    "REMOTE_BRANCH_REQUIRED",
    "REMOTE_MODE_REQUIRED",
    "REPO_LOCK_UNAVAILABLE",
];

/// What a records write adds: the product branch, the copy's own write, and the push.
const WRITE_CODES: &[&str] = &[
    "REMOTE_BRANCH_DENIED",
    "REMOTE_PUSH_FAILED",
    "REMOTE_PUSH_INCOMPLETE",
    "WRITE_FAILED",
];

/// The codes remote mode adds to the leaf `path` ([`begin_for_call`], [`judged`]).
pub fn codes_of(path: &str) -> Vec<&'static str> {
    if NO_COPY.contains(&path) {
        return Vec::new();
    }
    let settles =
        path == "gate check" || DECIDES.contains(&path) || super::NAMES_BRANCH.contains(&path);
    match super::class_of(path) {
        Some(Class::Unsupported) => vec!["REMOTE_OPERATION_UNSUPPORTED"],
        Some(Class::Local | Class::Product | Class::Remote) => Vec::new(),
        Some(Class::Record) => {
            let unsupported: &[&str] = if path == WATCHES {
                &["REMOTE_OPERATION_UNSUPPORTED"]
            } else {
                &[]
            };
            [READ_CODES, SETTLE_CODES, WRITE_CODES, unsupported].concat()
        }
        None if settles => [READ_CODES, SETTLE_CODES].concat(),
        None => READ_CODES.to_vec(),
    }
}

/// `main`'s start of a call in remote mode: refuse what remote mode does not do, make the copy ready for a read, the gate
/// or a records write, and open the write. Nothing for a local-mode repository. The refusal is the exit code of the
/// answer already printed.
pub fn begin_for_call(
    command_tree: &clap::Command,
    parsed: &clap::ArgMatches,
) -> Result<(), ExitCode> {
    begin(command_tree, &[parsed], false)
}

/// A batch's start: its elements `items` are one records commit, so they are one write. The elements of a batch that writes
/// no records each make the copy ready themselves.
pub fn begin_for_batch(
    command_tree: &clap::Command,
    items: &[clap::ArgMatches],
) -> Result<(), ExitCode> {
    begin(command_tree, &items.iter().collect::<Vec<_>>(), true)
}

fn begin(
    command_tree: &clap::Command,
    calls: &[&clap::ArgMatches],
    batch: bool,
) -> Result<(), ExitCode> {
    let Some(first) = calls.first() else {
        return Ok(());
    };
    let (command, leaf, names) = leaf_of(first);
    if NO_COPY.contains(&command.as_str())
        || !crate::run::entry::leaf_takes_repo(command_tree, &names)
    {
        return Ok(());
    }
    let repo = leaf
        .get_one::<PathBuf>("repo")
        .map_or_else(|| Path::new("."), PathBuf::as_path);
    let root = crate::context::resolve_repo_root(repo);
    if super::child() {
        return journal::join(&root).map_err(|error| {
            ExitCode::from(error.emit(&format!("canon {command}"), flag(leaf, "json")))
        });
    }
    let json = flag(leaf, "json");
    let label = format!("canon {command}");
    let refuse = |error: CliError| {
        go_home();
        ExitCode::from(error.emit(&label, json))
    };
    if !root.join("canon.yaml").is_file() {
        return Ok(());
    }
    // a canon.yaml that does not read is the leaf's own refusal, with the code of its subject
    let Ok(settings) = super::settings(&root) else {
        return Ok(());
    };
    let class = super::class_of(&command);
    let Some(settings) = settings else {
        // the records of a local-mode repository are the checked-out tree's: a branch to record on or read is never ignored
        let named = class == Some(Class::Record) || super::NAMES_BRANCH.contains(&command.as_str());
        let given = calls.iter().any(|call| {
            leaf_of(call)
                .1
                .try_get_one::<String>("branch")
                .is_ok_and(|branch| branch.is_some())
        });
        if named && given {
            return Err(refuse(refused("REMOTE_MODE_REQUIRED", "`--branch` names a records branch of a canon server, and this repository is in local mode: its records are the files of the checked-out branch").field("/branch").hint(atip::Hint::text("check out the branch, then run the command without `--branch`"))));
        }
        return Ok(());
    };
    if class == Some(Class::Unsupported) {
        // `migrate` runs its progress store step in remote mode and refuses the rest itself, `migrate-revert` refuses itself
        if command == "migrate" || command == "migrate-revert" {
            return Ok(());
        }
        return Err(refuse(refused("REMOTE_OPERATION_UNSUPPORTED", format!("`canon {command}` rewrites or deletes .canon/ as a whole, which remote mode does not do"))));
    }
    if matches!(class, Some(Class::Local | Class::Product | Class::Remote)) {
        return Ok(());
    }
    if command == WATCHES && flag(leaf, "watch") {
        return Err(refuse(refused("REMOTE_OPERATION_UNSUPPORTED", "`--watch` records until it is stopped, and in remote mode a write is one records commit that is on the server before the command answers").field("/watch").hint(atip::Hint::text("run the command without `--watch`, once for each set of files"))));
    }
    let need = if command == "gate check" {
        Need::Gate
    } else if DECIDES.contains(&command.as_str()) {
        Need::Decide
    } else if class != Some(Class::Record) {
        Need::Read
    } else if flag(leaf, "dry_run") {
        Need::Preview
    } else if crate::write_lock::holds(&command, |name| crate::write_lock::gives(leaf, name))
        .unwrap_or(true)
    {
        Need::Write
    } else {
        Need::Read
    };
    if batch && need != Need::Write {
        return Ok(());
    }
    let leaves: Vec<&clap::ArgMatches> = calls.iter().map(|call| leaf_of(call).1).collect();
    let access = Ask::of(&command, &leaves)
        .and_then(|ask| {
            let refers = refers(&ask, &leaves);
            Access::open(&root, settings, need, &ask, need == Need::Gate)
                .map(|access| (access, refers))
        })
        .map_err(|error| {
            // a read and the gate change nothing of the user's: the copy that could not be made ready is a read that failed and
            // may pass again, never the exit 1 of a gate that ran
            if need != Need::Write && error.code() == "WRITE_FAILED" {
                refused(
                    "REPO_UNAVAILABLE",
                    format!(
                        "the records copy could not be made ready for this read: {}",
                        error.message()
                    ),
                )
            } else {
                error
            }
        });
    let (access, refers) = access.map_err(&refuse)?;
    if need == Need::Write {
        open(access, command, json, refers).map_err(&refuse)?;
    }
    Ok(())
}

/// The changes the calls name, and the event ids among their values (a handoff's `--from`).
fn refers(ask: &Ask, leaves: &[&clap::ArgMatches]) -> BTreeSet<String> {
    let mut refers = ask.changes.clone();
    for leaf in leaves {
        for id in leaf.ids() {
            if let Ok(Some(values)) = leaf.try_get_many::<String>(id.as_str()) {
                refers.extend(
                    values
                        .filter(|value| WorkflowEventId::parse(value).is_ok())
                        .cloned(),
                );
            }
        }
    }
    refers
}

fn open(
    access: Access,
    command: String,
    json: bool,
    refers: BTreeSet<String>,
) -> Result<(), CliError> {
    let before = Before::of(&access)?;
    journal::beside(&access.copy, &before.specs, &before.receipts)?;
    *SESSION.lock().expect("the session is not poisoned") = Some(Session {
        access,
        command,
        json,
        refers,
        before,
    });
    Ok(())
}

/// Whether a write is open.
pub fn is_open() -> bool {
    SESSION
        .lock()
        .expect("the session is not poisoned")
        .is_some()
}

impl Before {
    fn of(access: &Access) -> Result<Before, CliError> {
        let drafts: Vec<String> = access
            .copy
            .drafts()?
            .into_iter()
            .map(|draft| draft.path)
            .collect();
        Ok(Before {
            drafts: access.copy.contents(&drafts),
            specs: product_specs(&access.root),
            receipts: receipts(&access.root),
        })
    }
}

/// The spec files outside `.canon/`, with their bytes: none unless canon.yaml keeps a spec root in the product tree.
pub(super) fn product_specs(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let copy = super::copy_dir(root);
    crate::inventory::load_spec_roots(&root.join("canon.yaml"))
        .unwrap_or_default()
        .iter()
        .filter(|spec| !spec.root.starts_with(&copy))
        .flat_map(|spec| canon_fmt::util::feature_files(&spec.root).collect::<Vec<_>>())
        .filter_map(|file| std::fs::read(&file).ok().map(|bytes| (file, bytes)))
        .collect()
}

pub(super) fn receipts(root: &Path) -> BTreeSet<PathBuf> {
    std::fs::read_dir(root.join(crate::idempotency::IDEMPOTENCY_DIR_REL))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect()
}

/// The files the command changed: what the status lists now and did not list before with these bytes.
fn written(session: &Session) -> Result<Vec<String>, CliError> {
    let now = session.access.copy.drafts()?;
    let paths: Vec<String> = now.into_iter().map(|draft| draft.path).collect();
    let bytes = session.access.copy.contents(&paths);
    Ok(paths
        .into_iter()
        .filter(|path| session.before.drafts.get(path) != bytes.get(path))
        .collect())
}

/// The spec files outside `.canon/` the command changed, made or removed.
fn written_specs(session: &Session) -> Vec<PathBuf> {
    let now = product_specs(&session.access.root);
    let before = &session.before.specs;
    now.keys()
        .chain(before.keys())
        .filter(|file| now.get(*file) != before.get(*file))
        .cloned()
        .collect()
}

/// [`put_back`], and whether nothing of the command is left: when something is (a full disk), the journal stays and the
/// next command takes it back, so it never passes for a hand edit.
fn undo(session: &Session, paths: &[String]) -> bool {
    put_back(session, paths);
    let clean = written(session).is_ok_and(|left| left.is_empty());
    if !clean {
        journal::keep();
    }
    clean
}

/// Put everything the command wrote back as it was before it ran, `paths` in the copy and what it wrote beside it.
fn put_back(session: &Session, paths: &[String]) {
    let copy = &session.access.copy;
    let mut from_index = Vec::new();
    for path in paths {
        let file = copy.dir.join(path);
        match session.before.drafts.get(path) {
            Some(Some(bytes)) => {
                let _ = std::fs::write(&file, bytes);
            }
            Some(None) => {
                let _ = std::fs::remove_file(&file);
            }
            None if copy
                .git()
                .args(["ls-files", "--error-unmatch", "--", path])
                .run()
                .is_ok() =>
            {
                from_index.push(path.as_str());
            }
            None => {
                let _ = std::fs::remove_file(&file);
            }
        }
    }
    if !from_index.is_empty() {
        let mut args = vec!["checkout-index", "-f", "--"];
        args.extend(from_index);
        let _ = copy.git().args(args).run();
    }
    let root = &session.access.root;
    for file in product_specs(root).keys() {
        if !session.before.specs.contains_key(file) {
            let _ = std::fs::remove_file(file);
        }
    }
    for (file, bytes) in &session.before.specs {
        if std::fs::read(file).ok().as_ref() != Some(bytes) {
            let _ = std::fs::write(file, bytes);
        }
    }
    for receipt in receipts(root).difference(&session.before.receipts) {
        let _ = std::fs::remove_file(receipt);
    }
}

/// What the write of `paths` is about: its records, the changes its command names, and the change of an event it names.
fn own_works(session: &Session, paths: &[String]) -> Works {
    let copy = &session.access.copy;
    let root = &session.access.root;
    let files: Vec<File> = paths
        .iter()
        .map(|path| File {
            path: path.clone(),
            bytes: std::fs::read(copy.dir.join(path)).ok(),
        })
        .collect();
    let mut works = Index::new(root, &files).works(&files);
    for named in &session.refers {
        if WorkflowEventId::parse(named).is_err() {
            works.changes.insert(named.clone());
            continue;
        }
        let records = Snapshot::new(&root.join(canon_store::storage::LEDGER_ROOT));
        let change = records
            .ledger(RecordKind::WorkflowEvent)
            .ok()
            .and_then(|read| {
                read.records.iter().find_map(|raw| {
                    (raw.0["event_id"].as_str() == Some(named)).then(|| raw.0["change_id"].clone())
                })
            });
        match change.as_ref().and_then(Value::as_str) {
            Some(change) => {
                works.changes.insert(change.to_string());
            }
            None => works.all = true,
        }
    }
    works
}

/// What the records that arrived between the commits `base` and `tip` are about: all work when git cannot list them.
fn arrived_works(copy: &Copy, base: &str, tip: &str) -> Works {
    let Ok(paths) = copy.changed(base, tip) else {
        return Works::everything();
    };
    let mut files = files_at(copy, tip, &paths);
    // a record that is gone from the tip is read as it was
    let gone: Vec<String> = files
        .iter()
        .filter(|file| file.bytes.is_none())
        .map(|file| file.path.clone())
        .collect();
    let mut before = files_at(copy, base, &gone).into_iter();
    for file in files.iter_mut().filter(|file| file.bytes.is_none()) {
        file.bytes = before.next().and_then(|file| file.bytes);
    }
    Index::new(&copy.root, &files).works(&files)
}

/// Run the open write until its records are on the server. `run` makes the command's files, from a clean copy each time, and
/// says whether to send them (an answer that is an error sends nothing); it gets the ids of the events a push without an
/// answer recorded. The answer that counts is the last one, with where its records landed (`None` for one not sent).
///
/// # Errors
/// The errors of [`send`]; the copy is as it was before the command.
pub fn judged<T>(mut run: impl FnMut(&str) -> (T, bool)) -> Result<(T, Option<Value>), CliError> {
    let session = SESSION.lock().expect("the session is not poisoned").take();
    let mut session = session.expect("a write is open");
    let mut tries = 0;
    let result = loop {
        match judge_once(&mut session, &mut run, &mut tries) {
            Ok(Some(answer)) => break Ok(answer),
            Ok(None) => {}
            Err(error) => break Err(error),
        }
    };
    go_home();
    result
}

/// One judgement and its pushes: `None` when a record of the same work arrived, the copy then clean at the new tip.
fn judge_once<T>(
    session: &mut Session,
    run: &mut impl FnMut(&str) -> (T, bool),
    tries: &mut usize,
) -> Result<Option<(T, Option<Value>)>, CliError> {
    let copy = session.access.copy.clone();
    let branch = session.access.records_branch().to_string();
    let base = copy.head().unwrap_or_default();
    let lost = lost_events(&copy, &branch)?;
    journal::runs()?;
    let (answer, sends) = run(&lost);
    let paths = written(session).inspect_err(|_| journal::keep())?;
    if let Err(error) = journal::wrote(&copy, &paths, &written_specs(session)) {
        undo(session, &paths);
        return Err(error);
    }
    if !sends {
        undo(session, &paths);
        return Ok(Some((answer, None)));
    }
    let landed = |commit: &str, pushed: bool| {
        Some(json!({"branch": branch, "commit": commit, "pushed": pushed}))
    };
    if paths.is_empty() {
        return Ok(Some((answer, landed(&base, false))));
    }
    let message = trailers(
        &session.access.root,
        &branch,
        &session.access.default,
        Op::Write,
    )
    .message(&format!("canon {}", session.command));
    let mut own: Option<Works> = None;
    let sent = send(&copy, &branch, &base, &[], &paths, &message, tries, |tip| {
        own.get_or_insert_with(|| own_works(session, &paths))
            .shares(&arrived_works(&copy, &base, tip))
    });
    match sent {
        Ok(Sent::Landed(commit)) => {
            let drafts: Vec<String> = session.before.drafts.keys().cloned().collect();
            advance(&copy, &branch, &base, &commit, &drafts);
            Ok(Some((answer, landed(&commit.commit, true))))
        }
        Ok(Sent::Same) => {
            undo(session, &paths);
            Ok(Some((answer, landed(&base, false))))
        }
        Ok(Sent::Stopped) => {
            if !undo(session, &paths) {
                return Err(failed("WRITE_FAILED", "another record of the same work landed first, and the files of this command could not be taken back to judge it again; nothing was recorded"));
            }
            let tip = copy.remote_tip(&branch).unwrap_or(base);
            journal::brings(&tip)?;
            copy.switch(&branch, &tip)?;
            session.before = Before::of(&session.access)?;
            Ok(None)
        }
        Err(error) => {
            undo(session, &paths);
            Err(error)
        }
    }
}

/// [`judged`] for a records write of `command` about `changes`, made in this process on the repository at `root` (the
/// dashboard's one write, a brief's approval). In local mode `run` runs once.
///
/// # Errors
/// The refusals of a records write ([`Access::open`]) and the errors of [`judged`].
pub fn judged_at<T>(
    root: &Path,
    command: &str,
    changes: &[ChangeId],
    mut run: impl FnMut() -> (T, bool),
) -> Result<(T, Option<Value>), CliError> {
    let Ok(Some(settings)) = super::settings(root) else {
        return Ok((run().0, None));
    };
    let ask = Ask {
        changes: changes.iter().map(ToString::to_string).collect(),
        ..Ask::default()
    };
    let opened = Access::open(root, settings, Need::Write, &ask, false)
        .and_then(|access| open(access, command.to_string(), true, ask.changes.clone()));
    if let Err(error) = opened {
        go_home();
        return Err(error);
    }
    let judged = judged(|_| run());
    answered();
    judged
}

/// What a child that makes the files of one command puts where its answer names the commit; its parent replaces it.
pub fn answer_mark() -> Option<String> {
    std::env::var(super::CHILD_ENV)
        .ok()
        .filter(|mark| !mark.is_empty())
}

/// `meta.x-canon.remote` of the success answer this process prints: a child's mark, or where its own write landed.
pub fn answer() -> Option<Value> {
    answer_mark()
        .map(Value::String)
        .or_else(|| LANDED.lock().expect("the landing is not poisoned").take())
}

/// Where the write of this process landed, for the answer it prints next.
pub fn set_answer(landed: Option<Value>) {
    *LANDED.lock().expect("the landing is not poisoned") = landed;
}

/// The line a text answer ends with.
pub fn landed_line(landed: &Value) -> Option<String> {
    let commit = landed["commit"].as_str().unwrap_or_default();
    (landed["pushed"] == true).then(|| {
        format!(
            "recorded on the records branch {} (commit {})",
            landed["branch"].as_str().unwrap_or_default(),
            &commit[..commit.len().min(12)]
        )
    })
}

/// The environment of a child that makes files for a write: `mark` as [`answer_mark`] reads it, and the events of pushes
/// without an answer.
pub fn child_env(command: &mut std::process::Command, mark: &str, lost: &str) {
    command
        .stdin(Stdio::null())
        .env(super::CHILD_ENV, mark)
        .env(LOST_ENV, lost);
    match journal::id() {
        Some(id) => command.env(journal::ENV, id),
        None => command.env_remove(journal::ENV),
    };
    // `--as` of a request read from stdin is not on the child's line
    if let Some(role) = crate::role::declared() {
        command.env(crate::role::ENV, role.as_str());
    }
}

/// `main`'s run of the open write: the command `line` in a child, its records on the server, then its answer. `None` with
/// no write open.
pub fn run_call(line: impl FnOnce() -> Vec<OsString>) -> Option<ExitCode> {
    let (label, json) = {
        let session = SESSION.lock().expect("the session is not poisoned");
        let session = session.as_ref()?;
        (format!("canon {}", session.command), session.json)
    };
    let mark = format!("canon-remote-{}", ulid::Ulid::new());
    let line = line();
    let result = judged(|lost| {
        let output = std::env::current_exe().and_then(|exe| {
            let mut command = std::process::Command::new(exe);
            child_env(command.args(&line), &mark, lost);
            command.output()
        });
        let sends = output.as_ref().is_ok_and(|output| output.status.success());
        (output, sends)
    });
    let exit_of = |output: &Output| {
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        output
            .status
            .code()
            .and_then(|code| u8::try_from(code).ok())
    };
    Some(match result {
        Err(error) => ExitCode::from(error.emit(&label, json)),
        Ok((Err(error), _)) => ExitCode::from(
            failed(
                "INTERNAL",
                format!("canon cannot run itself to make the records: {error}"),
            )
            .emit(&label, json),
        ),
        Ok((Ok(output), landed)) => {
            let said = String::from_utf8_lossy(&output.stdout);
            match landed {
                Some(landed) if json => crate::json_out::print_landed(
                    said.replace(&format!("\"{mark}\""), &landed.to_string())
                        .trim_end(),
                ),
                Some(landed) => {
                    print!("{said}");
                    if let Some(line) = landed_line(&landed) {
                        println!("{line}");
                    }
                }
                None => print!("{said}"),
            }
            // a child killed by a signal has no code: a failure like any other
            ExitCode::from(exit_of(&output).unwrap_or(1))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// remote.any-worktree.28 (F3): when git cannot list what arrived, that is all work, so the write is judged again: an
    /// empty list would send it again unjudged.
    #[test]
    fn remote_any_worktree_28_arrivals_git_cannot_list_are_all_work() {
        let dir = tempfile::tempdir().expect("a repository");
        let copy = Copy::new(dir.path(), None);
        std::fs::create_dir_all(&copy.dir).expect("the copy's folder");
        copy.text(&["init", "-q"]).expect("git init");
        copy.text(&["commit", "-q", "--allow-empty", "-m", "records"])
            .expect("a commit");
        let head = copy.head().expect("the commit");
        let missing = "1".repeat(40);
        assert_eq!(
            copy.changed(&head, &missing).map_err(|error| error.code()),
            Err("REPO_UNAVAILABLE")
        );
        assert!(arrived_works(&copy, &head, &missing).all);
        assert!(!arrived_works(&copy, &head, &head).all);
    }
}
