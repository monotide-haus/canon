//! A repository without code: its making, and bringing in the works of another tool while it is closed.
//!
//! - It holds records alone, for example the works of repositories the server does not have. One commit that the server makes,
//!   with [`SETTINGS`] and nothing else, stands where the code of other repositories is, so everything that asks for the code
//!   finds a commit.
//! - **Closed** ([`create`]) means that no call reads it or writes in it, and the works of other repositories say that they were
//!   not compared with it. So nobody is told that a work is not there which is still on its way. [`open`] ends that, once.
//! - **Bringing in** ([`import_works`]) is one run of `canon works-import` and one commit: a server that is killed has all of the
//!   file or nothing. A preview reads a closed repository too: with the file that was brought in it compares each line with
//!   its record.

use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};

use crate::code::{self, Code};
use crate::git::Git;
use crate::import::{check_out, index_scenarios, save};
use crate::run::{Code as _, Folder, Records as _, Repository, StoreError, Writer, RECORDS_REF};
use crate::store::{
    at, entries, init, is_closed, revision, set_closed, unavailable, Store, CANON_YAML,
};
use crate::works;

/// The `canon.yaml` a repository without code begins with.
const SETTINGS: &str = "storage:\n  mode: local\n";
/// The longest canon may take to read a file of works, or every record of a repository.
const LONGEST: Duration = Duration::from_mins(15);
/// The name the server's own work is recorded under.
const SERVER: &str = "canon-server";

fn invalid(what: &str, problem: impl Into<String>) -> StoreError {
    StoreError::Invalid {
        what: what.to_string(),
        problem: problem.into(),
    }
}

/// Make the repository `repository`, which has no code, with empty records. `closed`: nobody reads it or writes in it until
/// [`open`].
///
/// # Errors
/// [`StoreError::Exists`] when the store has it; [`StoreError::Invalid`] when the settings do not say that it has no code, or the
/// git host has records of it; [`StoreError::Unavailable`] when a host or canon gives no answer. The store then has nothing of it.
pub fn create(
    store: &Store,
    code: &Code,
    canon: &Path,
    repository: &Repository,
    closed: bool,
) -> Result<Value, StoreError> {
    if !code.is_without(repository) {
        return Err(invalid(
            "repository",
            "is not under `repositories` in the server's settings with `code: none`; one with code is moved in with `canon-server import`",
        ));
    }
    store.create(repository, |folder| {
        init(folder, "")?;
        store.not_on_host_yet(repository, folder)?;
        let commit = first_commit(folder)?;
        code::stand_for_code(folder, &commit)?;
        check_out(folder, &entries(folder, &commit, &[])?, &[])?;
        index_scenarios(repository, canon, folder, &commit)?;
        save(folder, "create", &commit, &[])?;
        if closed {
            set_closed(folder, true)?;
        }
        // one of this name may have been here before: its holds and drafts are not those of the new one
        if works::has_database(store)? {
            let made = Folder {
                path: folder,
                commit: &commit,
                history: RECORDS_REF,
            };
            read_works(
                store,
                canon,
                repository,
                &made,
                &["works-index", "--afresh"],
            )?;
        }
        store.publish_new(repository, folder)?;
        Ok(json!({
            "repository": repository.to_string(),
            "commit": commit,
            "revision": revision(folder)?,
            "closed": closed,
        }))
    })
}

/// The commit with [`SETTINGS`] alone.
fn first_commit(folder: &Path) -> Result<String, StoreError> {
    let blob = Git::new(folder, ["hash-object", "-w", "--stdin"])
        .stdin(SETTINGS)
        .text()?;
    let tree = Git::new(folder, ["mktree"])
        .stdin(format!("100644 blob {blob}\t{CANON_YAML}\n"))
        .text()?;
    let mut commit = Git::new(
        folder,
        ["commit-tree", &tree, "-m", "a repository without code"],
    );
    for (name, value) in [
        ("GIT_AUTHOR_NAME", SERVER),
        ("GIT_AUTHOR_EMAIL", "actor@canon.invalid"),
        ("GIT_COMMITTER_NAME", SERVER),
        ("GIT_COMMITTER_EMAIL", "token@canon.invalid"),
    ] {
        commit = commit.env(name, value);
    }
    Ok(commit.text()?)
}

fn read_works(
    store: &Store,
    canon: &Path,
    repository: &Repository,
    folder: &Folder<'_>,
    words: &[&str],
) -> Result<(), StoreError> {
    let answer = works::run_in(store, canon, (repository, true), folder, words, LONGEST)?;
    if answer["ok"] == true {
        return Ok(());
    }
    Err(unavailable(format!(
        "canon cannot read the works of {repository}: {}",
        said(&answer)
    )))
}

/// The code and the message of the refusal `answer`.
fn said(answer: &Value) -> String {
    let error = &answer["error"];
    format!(
        "{}: {}",
        error["code"].as_str().unwrap_or("INTERNAL"),
        error["message"].as_str().unwrap_or_default()
    )
}

/// Open the closed repository `repository`, after canon read its works: whether it was closed.
///
/// # Errors
/// [`StoreError::NotFound`]; [`StoreError::Unavailable`] when canon cannot read its works. It is then closed as before.
pub fn open(store: &Store, canon: &Path, repository: &Repository) -> Result<Value, StoreError> {
    let commit = tip(store, repository)?;
    let changed = store.exclusive(repository, |path| {
        if !is_closed(path)? {
            return Ok(false);
        }
        let folder = Folder {
            path,
            commit: &commit,
            history: RECORDS_REF,
        };
        read_works(store, canon, repository, &folder, &["works-index"])?;
        set_closed(path, false)?;
        Ok(true)
    })?;
    Ok(json!({"repository": repository.to_string(), "closed": false, "changed": changed}))
}

fn tip(store: &Store, repository: &Repository) -> Result<String, StoreError> {
    code::tip(&store.folder(repository)?)?
        .ok_or_else(|| unavailable("the repository has no commit in place of its code"))
}

/// What came of a file of works.
#[derive(Debug)]
pub enum Brought {
    /// canon's report.
    In(Value),
    /// Nothing of it was kept: why, and canon's report with what is wrong, when it read the file.
    Refused(String, Value),
}

/// Bring the works of the file `input` into `repository`, one JSON object a line, all or none. `preview`: only say what would come
/// of it, and what of it is there already.
///
/// # Errors
/// [`StoreError::NotFound`]; [`StoreError::Invalid`] when the repository has code, or is open and this is no preview; what a
/// write of the repository answers otherwise. Nothing is then kept.
pub fn import_works(
    store: &Store,
    code: &Code,
    canon: &Path,
    repository: &Repository,
    input: &Path,
    preview: bool,
) -> Result<Brought, StoreError> {
    if !code.is_without(repository) {
        return Err(invalid(
            "repository",
            "has code; works are brought into one that the settings name with `code: none`",
        ));
    }
    let commit = tip(store, repository)?;
    if !preview && !store.is_closed(repository)? {
        return Err(invalid(
            "repository",
            "is open, and somebody may work in it already; works are brought into one made with `canon-server create --closed`",
        ));
    }
    let file = at("resolve", input, std::path::absolute(input))?;
    let file = file.to_string_lossy();
    let mut words = vec![
        "works-import",
        "--file",
        &file,
        "--actor",
        SERVER,
        "--session",
        "import-works",
    ];
    let mut answer = None;
    if preview {
        words.push("--dry-run");
        store.read(repository, &commit, &mut |folder| {
            let of = (repository, true);
            answer = Some(works::run_in(store, canon, of, folder, &words, LONGEST));
        })?;
    } else {
        let writer = Writer {
            token: SERVER,
            actor: "",
            session: "",
            call: "",
        };
        let run = &mut |folder: &Folder<'_>| {
            let of = (repository, true);
            let ran = works::run_in(store, canon, of, folder, &words, LONGEST);
            let keep = ran.as_ref().is_ok_and(|answer| answer["ok"] == true);
            answer = Some(ran);
            keep
        };
        store.write(repository, &commit, &writer, "works-import", &[], run)?;
    }
    let mut answer = answer.ok_or_else(|| unavailable("canon did not run"))??;
    if answer["ok"] == true {
        return Ok(Brought::In(answer["data"].take()));
    }
    let why = said(&answer);
    Ok(Brought::Refused(why, answer["data"].take()))
}
