//! Backup and restore. A backup of one repository is the folder `<out>/<owner>/<name>/`:
//!
//! | file | holds |
//! | --- | --- |
//! | `repository.bundle` | every ref of its git folder: the records with their history, the product's commits, the pins |
//! | `progress.db` (and its `-wal`) | canon's progress database, when there is one |
//! | `backup.json` | when it was made, the revision, the default branch, the address of the code |
//!
//! Files in git LFS are in no bundle. They lie once for all backups of the repository in `<out>/<owner>/<name>@files/`, each
//! under its hash: a backup adds those that are new and removes none.
//!
//! `<out>/works.db` is the database of the works of all repositories, and `<out>/works-private/` holds the events of private works,
//! which no bundle has.
//!
//! It is written beside the last one and then takes its place. The last one is kept as `<name>@<commit>` when the
//! repository's history does not contain it, for example after the repository was imported anew.

use std::fs::{self, File};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use canon_model::paths;
use serde_json::{json, Value};

use crate::code;
use crate::git::Git;
use crate::host::ASIDE;
use crate::import::{copy_progress, unchanged};
use crate::lfs;
use crate::run::{Repository, StoreError, RECORDS_REF};
use crate::store::{
    at, entries, init, is_closed, records_tip, revision, set_closed, settle, unavailable, Store,
};
use crate::uploads::is_sha256;
use crate::works;

const BUNDLE: &str = "repository.bundle";
const FACTS: &str = "backup.json";
/// What the folder with the files in git LFS adds to the repository's name.
const FILES: &str = "files";
/// How the name of a file begins that is not whole yet.
const PART: &str = ".part-";
/// How long git may take to write or read one bundle.
const BUNDLING: Duration = Duration::from_mins(30);
const HOUR: Duration = Duration::from_hours(1);

/// Back every repository up into `out`: what was written. The binary `canon` copies the database of the works; `private` is where
/// the events of private works are kept.
///
/// # Errors
/// When `out` cannot be used, or a repository or the works failed; the others are written all the same.
pub fn backup(
    store: &Store,
    canon: &Path,
    private: Option<&Path>,
    out: &Path,
) -> Result<Value, StoreError> {
    let out = at("resolve", out, std::path::absolute(out))?;
    let (mut written, mut failed) = (Vec::new(), Vec::new());
    let works = works::back_up(store, canon, &out).unwrap_or_else(|cause| {
        failed.push(format!("the works: {cause}"));
        false
    });
    for repository in store.repositories()? {
        match one(store, &repository, &out) {
            Ok(facts) => written.push(facts),
            Err(cause) => failed.push(format!("{repository}: {cause}")),
        }
    }
    if let Some(Err(cause)) = private.map(|private| works::back_up_private(private, &out)) {
        failed.push(format!("the private works: {cause}"));
    }
    if failed.is_empty() {
        Ok(json!({"backups": written, "works": works}))
    } else {
        Err(unavailable(format!(
            "{} backups were made and {} failed: {}",
            written.len(),
            failed.len(),
            failed.join("; ")
        )))
    }
}

fn one(store: &Store, repository: &Repository, out: &Path) -> Result<Value, StoreError> {
    let folder = store.folder(repository)?;
    // the hourly backup and an operator's own write to the same places: one after the other
    let turn = folder.join(".git/canon-backup.lock");
    let turn_file = at("open", &turn, File::create(&turn))?;
    at("lock", &turn, turn_file.lock())?;
    let owner = out.join(repository.owner());
    let place = owner.join(repository.name());
    // `@` is in no repository's name
    let beside = |what: &str| owner.join(format!("{}@{what}", repository.name()));
    let new = beside("new");
    if new.exists() {
        at("remove", &new, fs::remove_dir_all(&new))?;
    }
    at("make", &new, fs::create_dir_all(&new))?;
    // the database first: the records may then be newer than it, never older
    let progress = store.exclusive(repository, |folder| {
        copy_progress(&folder.join(paths::CANON_DIR), &new)
    })?;
    let bundle = new.join(BUNDLE);
    let path = bundle.display().to_string();
    Git::new(&folder, ["bundle", "create", "-q", &path, "--all"])
        .limit(BUNDLING)
        .run()?;
    let kept = beside(FILES);
    sweep_parts(&kept)?;
    let files = copy_new(&folder.join(lfs::OBJECTS), &kept)?;
    let heads = Git::new(&folder, ["bundle", "list-heads", &path, RECORDS_REF]).text()?;
    let records = heads.split(' ').next().unwrap_or_default();
    let default = Git::new(
        &folder,
        ["symbolic-ref", "-q", "--short", "refs/remotes/origin/HEAD"],
    )
    .answer()?
    .and_then(|name| name.strip_prefix("origin/").map(str::to_string));
    let facts = json!({
        "repository": repository.to_string(),
        "madeAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "records": records,
        "revision": revision(&folder)?,
        "defaultBranch": default,
        "origin": Git::new(&folder, ["config", "remote.origin.url"]).answer()?,
        "progress": progress,
        "closed": is_closed(&folder)?,
        "newFiles": files,
    });
    let path = new.join(FACTS);
    at("write", &path, fs::write(&path, format!("{facts:#}\n")))?;
    for file in [&bundle, &path] {
        at(
            "save",
            file,
            File::open(file).and_then(|file| file.sync_all()),
        )?;
    }

    let old = beside("old");
    if old.exists() {
        at("remove", &old, fs::remove_dir_all(&old))?;
    }
    if place.exists() {
        let last = place.join(BUNDLE).display().to_string();
        let held = Git::new(&folder, ["bundle", "list-heads", &last, RECORDS_REF]).answer()?;
        let held = held
            .as_deref()
            .and_then(|heads| heads.split(' ').next())
            .filter(|sha| !sha.is_empty());
        let aside = match held {
            Some(sha) if !contains(&folder, sha)? => beside(&sha[..8.min(sha.len())]),
            _ => beside("old"),
        };
        at("move", &place, fs::rename(&place, &aside))?;
    }
    at("move", &new, fs::rename(&new, &place))?;
    if old.exists() {
        at("remove", &old, fs::remove_dir_all(&old))?;
    }
    Ok(facts)
}

/// Copy the files below `from` that `to` does not have whole, whose names are the hashes of their bytes: how many.
fn copy_new(from: &Path, to: &Path) -> Result<usize, StoreError> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut copied = 0;
    // under its name only when it is whole, and under no name another process uses
    let part = to.join(format!(
        "{PART}{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut folders = vec![from.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let listed = match fs::read_dir(&folder) {
            Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => continue,
            listed => at("list", &folder, listed)?,
        };
        for entry in listed {
            let path = at("list", &folder, entry)?.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            // what a backup that was killed left in `from`
            if !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_sha256)
            {
                continue;
            }
            // `<2 of the hash>/<2 more>/<hash>`
            let Ok(name) = path.strip_prefix(from) else {
                continue;
            };
            let place = to.join(name);
            let size = |path: &Path| path.metadata().map(|held| held.len());
            if size(&place).is_ok_and(|held| size(&path).is_ok_and(|whole| whole == held)) {
                continue;
            }
            if let Some(dir) = place.parent() {
                at("make", dir, fs::create_dir_all(dir))?;
            }
            at("copy", &path, fs::copy(&path, &part))?;
            at(
                "save",
                &part,
                File::open(&part).and_then(|file| file.sync_all()),
            )?;
            at("copy", &place, fs::rename(&part, &place))?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// Remove what a backup that was killed left in `kept`, for the one that has the turn.
fn sweep_parts(kept: &Path) -> Result<(), StoreError> {
    let listed = match fs::read_dir(kept) {
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        listed => at("list", kept, listed)?,
    };
    for entry in listed {
        let entry = at("list", kept, entry)?;
        if entry.file_name().to_string_lossy().starts_with(PART) {
            at("remove", &entry.path(), fs::remove_file(entry.path()))?;
        }
    }
    Ok(())
}

/// Whether the history of the records has the commit `sha`.
fn contains(folder: &Path, sha: &str) -> Result<bool, StoreError> {
    let args = ["merge-base", "--is-ancestor", sha, RECORDS_REF];
    Ok(Git::new(folder, args).answer()?.is_some())
}

/// [`backup`] now and every hour after it, for a thread of the serving process, and pack the loose objects the writes left.
/// It does not return.
pub fn hourly(store: &Store, canon: &Path, private: Option<&Path>, out: &Path) {
    loop {
        let line = match backup(store, canon, private, out) {
            Ok(report) => {
                json!({"event": "backup", "repositories": report["backups"].as_array().map(Vec::len)})
            }
            Err(failure) => json!({"event": "backup", "error": failure.to_string()}),
        };
        eprintln!("{line}");
        for repository in store.repositories().unwrap_or_default() {
            let packed = store.folder(&repository).and_then(|folder| {
                Git::new(&folder, ["gc", "--auto", "--quiet"])
                    .config("gc.auto", "2000")
                    .config("gc.autoDetach", "false")
                    .limit(BUNDLING)
                    .run()?;
                Ok(())
            });
            if let Err(failure) = packed {
                eprintln!(
                    "{}",
                    json!({"event": "pack", "repository": repository.to_string(), "error": failure.to_string()})
                );
            }
        }
        std::thread::sleep(HOUR);
    }
}

/// Bring `repository` back from the backups in `from`, the folder [`backup`] wrote to: what was restored.
///
/// # Errors
/// [`StoreError::Exists`] when the store has the repository; [`StoreError::Invalid`] when there is no backup of it, or its
/// records live on a git host that has them;
/// [`StoreError::Unavailable`] when it cannot be read or a file does not have its hash. The store then has nothing of it.
pub fn restore(store: &Store, repository: &Repository, from: &Path) -> Result<Value, StoreError> {
    let owner = at("resolve", from, std::path::absolute(from))?.join(repository.owner());
    let from = owner.join(repository.name());
    let kept = owner.join(format!("{}@{FILES}", repository.name()));
    let facts = from.join(FACTS);
    let missing = || StoreError::Invalid {
        what: from.display().to_string(),
        problem: "holds no backup of the repository".to_string(),
    };
    if !at("read", &facts, facts.try_exists())? {
        return Err(missing());
    }
    let facts: Value = serde_json::from_slice(&at("read", &facts, fs::read(&facts))?)
        .map_err(|cause| unavailable(format!("{} is damaged: {cause}", facts.display())))?;
    store.create(repository, |folder| {
        init(folder, facts["origin"].as_str().unwrap_or_default())?;
        let bundle = from.join(BUNDLE).display().to_string();
        Git::new(
            folder,
            [
                "fetch",
                "-q",
                "--no-write-fetch-head",
                &bundle,
                "+refs/*:refs/*",
            ],
        )
        .limit(BUNDLING)
        .run()?;
        if let Some(branch) = facts["defaultBranch"].as_str() {
            code::set_default_branch(folder, branch)?;
        }
        if let Some(tip) = code::tip(folder)? {
            Git::new(folder, ["update-ref", "--no-deref", "HEAD", &tip]).run()?;
        }
        copy_new(&kept, &folder.join(lfs::OBJECTS))?;
        settle(folder)?;
        let missing: Vec<String> = lfs::of_tree(folder, RECORDS_REF)?
            .into_iter()
            .filter(|(_, file)| !file.is_held(folder))
            .map(|(path, _)| path)
            .collect();
        let files = entries(folder, RECORDS_REF, &[])?;
        unchanged(folder, folder, &files)?;
        let progress = copy_progress(&from, &folder.join(paths::CANON_DIR))?;
        // writes whose callers never got an answer: their repeat writes them again
        Git::new(folder, ["update-ref", "-d", ASIDE]).run()?;
        // before it can be seen: what came in of it may be a part
        let closed = facts["closed"] == true;
        if closed {
            set_closed(folder, true)?;
        }
        store.publish_new(repository, folder)?;
        Ok(json!({
            "repository": repository.to_string(),
            "madeAt": facts["madeAt"],
            "records": records_tip(folder)?,
            "revision": revision(folder)?,
            "files": files.len(),
            "missingFiles": missing,
            "progress": progress,
            "closed": closed,
        }))
    })
}
