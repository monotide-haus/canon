//! `canon-server migrate`: the record files of a repository in the layout this canon reads, moved by `canon migrate` in one
//! commit. Until then canon answers every call of the repository with `MIGRATION_REQUIRED`. [`crate::import`] does the same
//! before the first commit of a repository.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use canon_model::paths;
use serde_json::{json, Value};

use crate::code;
use crate::run::{
    canon_command, finish, own_environment, Folder, Records as _, Repository, StoreError, Writer,
};
use crate::store::{at, unavailable, Store};

/// The longest one run of canon may take: it reads and writes every record of the repository.
const TIMEOUT: Duration = Duration::from_mins(15);

/// The name the server's own work is recorded under.
const SERVER: &str = "canon-server";

/// The answer of a person to the move of the policy, which whoever runs the server passes on: the options of `canon policy
/// approve` for a relayed approval.
#[derive(Debug)]
pub struct Approval<'a> {
    pub approver: &'a str,
    pub note: &'a str,
    /// The tool the person was asked with.
    pub relayed_via: &'a str,
    /// Where the person answered.
    pub relay_ref: &'a str,
}

/// Move the record files of `repository`, and with an `approval` the old keys of its policy: whether there was anything to
/// move, and what was done.
///
/// # Errors
/// [`StoreError::NotFound`]; [`StoreError::Invalid`] when canon refuses, with its reason; what a write of the repository
/// answers otherwise. The records are then as they were.
pub fn migrate(
    store: &Store,
    canon: &Path,
    repository: &Repository,
    approval: Option<&Approval<'_>>,
) -> Result<Value, StoreError> {
    let commit = code::tip(&store.folder(repository)?)?
        .ok_or_else(|| unavailable("the default branch of the product is not known"))?;
    let writer = Writer {
        token: SERVER,
        actor: "",
        session: "",
        call: "",
    };
    let mut done = None;
    let revision = store.write(
        repository,
        &commit,
        &writer,
        "migrate",
        &[],
        &mut |folder| {
            let moved = move_files(canon, folder, approval);
            let keep = matches!(&moved, Ok(moved) if moved.effects.is_some());
            done = Some(moved);
            keep
        },
    )?;
    let moved = done.ok_or_else(|| unavailable("canon did not run"))??;
    Ok(json!({
        "repository": repository.to_string(),
        "changed": moved.effects.is_some(),
        "effects": moved.effects.unwrap_or_default(),
        "warnings": moved.warnings,
        "revision": revision,
    }))
}

/// What [`move_files`] did.
pub(crate) struct Moved {
    /// What `canon migrate` says it did, `None` when nothing had to move.
    pub(crate) effects: Option<Vec<Value>>,
    /// What it leaves as it is: a file of another name (`RECORD_MISNAMED`), a policy that a person has to approve
    /// (`POLICY_MIGRATION_WAITS`).
    pub(crate) warnings: Vec<Value>,
}

/// Run `canon migrate` in `folder`, preview and commit, until it has nothing left to do. Without an `approval` the policy
/// stays as it is.
pub(crate) fn move_files(
    canon: &Path,
    folder: &Folder<'_>,
    approval: Option<&Approval<'_>>,
) -> Result<Moved, StoreError> {
    let words = approval.map_or_else(Vec::new, |given| {
        vec!["--approver", given.approver, "--note", given.note]
    });
    // the approval says that the server recorded it for the person
    let relay = approval.map_or_else(Vec::new, |given| {
        vec![
            "--relayed-via",
            given.relayed_via,
            "--relay-ref",
            given.relay_ref,
            "--as",
            "orchestrator",
            "--actor",
            SERVER,
        ]
    });
    let mut effects: Option<Vec<Value>> = None;
    let mut last = Value::Null;
    loop {
        let mut answer = run(canon, folder, &words)?;
        let preview = &mut answer["data"];
        let Some(plan) = preview["planDigest"].as_str() else {
            // the last preview sees the records as they stay
            let warnings = match answer["meta"]["warnings"].take() {
                Value::Array(warnings) => warnings
                    .into_iter()
                    .filter(|warning| {
                        warning["code"] == "RECORD_MISNAMED"
                            || warning["code"] == "POLICY_MIGRATION_WAITS"
                    })
                    .collect(),
                _ => Vec::new(),
            };
            return Ok(Moved { effects, warnings });
        };
        if last == *plan {
            return Err(unavailable(
                "`canon migrate` did what it had planned and plans it again",
            ));
        }
        let done = run(
            canon,
            folder,
            &[
                &["--commit", "--plan-digest", plan],
                words.as_slice(),
                relay.as_slice(),
            ]
            .concat(),
        )?;
        // the history of the records is what takes a move back here
        let journal = folder.path.join(paths::MIGRATE_JOURNAL_FILE);
        if at("read", &journal, journal.try_exists())? {
            at("remove", &journal, std::fs::remove_file(&journal))?;
        }
        let did = done["data"]["effects"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        effects.get_or_insert_default().extend(did);
        last = preview["planDigest"].take();
    }
}

/// The answer of one `canon migrate --json` that succeeded.
fn run(canon: &Path, folder: &Folder<'_>, options: &[&str]) -> Result<Value, StoreError> {
    let broken = |why: &dyn std::fmt::Display| unavailable(format!("`canon migrate`: {why}"));
    let mut child = canon_command(canon, &own_environment())
        .arg("migrate")
        .args(options)
        .args(["--repo", ".", "--json"])
        .current_dir(folder.path)
        .env("CANON_CODE_COMMIT", folder.commit)
        .env("CANON_RECORDS_REF", folder.history)
        .env("CANON_SERVED", "1")
        .stdin(Stdio::null())
        .spawn()
        .map_err(|problem| broken(&problem))?;
    let (stdout, _, _) = finish(&mut child, Instant::now() + TIMEOUT)
        .map_err(|problem| broken(&problem))?
        .ok_or_else(|| broken(&"did not end in time"))?;
    let answer: Value =
        serde_json::from_slice(&stdout).map_err(|_not_json| broken(&"gave no answer"))?;
    if answer["ok"] == true {
        return Ok(answer);
    }
    let error = &answer["error"];
    let mut problem = format!(
        "cannot be migrated: {}: {}",
        error["code"].as_str().unwrap_or("INTERNAL"),
        error["message"].as_str().unwrap_or_default()
    );
    if let Some(hint) = error["hint"]["text"].as_str() {
        problem = format!("{problem}; {hint}");
    }
    Err(StoreError::Invalid {
        what: "repository".to_string(),
        problem,
    })
}
