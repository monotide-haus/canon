//! What a person does with the records of a hosted repository: publishing them, and confirming what was replaced.

use serde_json::{json, Value};

use super::refs::{forget, host_tips, is_in, now, object, tag, tags};
use super::tend::hosted;
use super::trouble::Trouble;
use super::{ASIDE, CONFIRMED, OPERATION, REPLACED};
use crate::code::FIRST_FETCH;
use crate::git::Git;
use crate::lfs;
use crate::run::{
    Acting, Caller, Invocation, Kind, Operations, Output, Repositories, Repository, StoreError,
};
use crate::store::{records_tip, refill, unavailable, Store};

/// `canon-server publish`: put the records on a host whose branch somebody emptied, and make the attached files whole on both
/// sides: the host gets those it lost, the server those it does not have.
///
/// # Errors
/// When the repository is not on a host, or the host did not take them.
pub fn publish(store: &Store, repository: &Repository) -> Result<Value, StoreError> {
    let host = store.host_of(repository).ok_or_else(not_on_a_host)?;
    let folder = store.folder(repository)?;
    let line = store.hosting.line(repository);
    let turn = line.alone();
    turn.across(&folder, FIRST_FETCH)?;
    let remote = host.remote(repository).map_err(unavailable)?;
    let tips = host_tips(&folder, &remote).map_err(unavailable)?;
    if tips.records.is_some() {
        store.agree(host, repository).map_err(unavailable)?;
    } else {
        store
            .know_pins(repository, &folder, &remote, tips.pins)
            .map_err(unavailable)?;
        // writes nobody got an answer to go with the rest: a repeat of one finds its record
        let mut end = records_tip(&folder)?;
        if let Some(aside) = object(&folder, ASIDE)? {
            if is_in(&folder, &end, &aside)? {
                end = aside;
            }
        }
        store
            .send_all(repository, &folder, &remote, &end)
            .map_err(unavailable)?;
        store.put_on(repository, &end)?;
        forget(&folder, ASIDE)?;
        hosted(&folder)?;
    }
    let tip = records_tip(&folder)?;
    let files = lfs::of_tree(&folder, &tip)?;
    let (paths, files): (Vec<String>, Vec<lfs::Pointer>) = files.into_iter().unzip();
    lfs::send(&folder, &remote, &files, FIRST_FETCH)
        .map_err(|failed| unavailable(Trouble::from(failed)))?;
    let missing =
        Store::bring_files(repository, &folder, &remote, &tip, FIRST_FETCH).map_err(unavailable)?;
    store.exclusive(repository, |folder| refill(folder, &paths))?;
    Ok(json!({
        "repository": repository.to_string(),
        "records": tip,
        "missingFiles": missing,
    }))
}

fn not_on_a_host() -> StoreError {
    StoreError::Invalid {
        what: "repository".to_string(),
        problem: "is not named under `records.repositories` in the settings".to_string(),
    }
}

/// `canon-server replaced --confirmed <commit> --by <name>`: from now on nobody is told of the writes kept as `commit`, and
/// they stop no gate any more.
///
/// # Errors
/// [`StoreError::Invalid`] when nothing is kept as that commit, or while a record of it that could have stopped a change
/// still open has no newer one of its kind; [`StoreError::Unavailable`] when canon does not say.
pub fn confirm(
    store: &Store,
    operations: &Operations,
    repository: &Repository,
    commit: &str,
    by: &str,
) -> Result<(), StoreError> {
    let folder = store.folder(repository)?;
    let left = tags(&folder, REPLACED)?;
    let mut found = left
        .iter()
        .map(|(kept, _)| kept)
        .filter(|kept| commit.len() >= 8 && kept.starts_with(commit));
    let invalid = |problem: String| StoreError::Invalid {
        what: "confirmed".to_string(),
        problem,
    };
    let (Some(kept), None) = (found.next(), found.next()) else {
        return Err(invalid(format!("names no kept commit: {commit}")));
    };
    let open = still_open(operations, repository, kept)?;
    if !open.is_empty() {
        return Err(invalid(format!(
            "cannot end while these records are missing without a newer one of their kind: {}; have them written again first",
            open.join("; ")
        )));
    }
    let facts = json!({"by": by, "at": now()});
    tag(&folder, &format!("{CONFIRMED}{kept}"), kept, &facts)
}

/// The records kept as `kept` that hold the confirmation back, as `canon records missing` lists them.
fn still_open(
    operations: &Operations,
    repository: &Repository,
    kept: &str,
) -> Result<Vec<String>, StoreError> {
    let server = Caller {
        kind: Kind::Agent,
        name: "canon-server".to_string(),
        repositories: Repositories::All,
        may_approve: false,
        may_write: false,
        ci: None,
    };
    let unsaid = |why: &dyn std::fmt::Display| {
        unavailable(format!(
            "canon does not say which records are missing: {why}"
        ))
    };
    let answer = operations
        .call(Invocation {
            repository,
            operation: "records.missing",
            input: serde_json::Map::new(),
            commit: None,
            caller: &server,
            acting: Acting::Agent {
                actor: None,
                session: None,
                session_origin: None,
                role: None,
            },
            key: None,
            files: Vec::new(),
            output: Output::Json,
        })
        .map_err(|refusal| unsaid(&refusal.message()))?;
    let document: Value =
        serde_json::from_str(&answer.run.stdout).map_err(|problem| unsaid(&problem))?;
    let open = document["data"]["open"]
        .as_array()
        .filter(|_| answer.run.exit == 0)
        .ok_or_else(|| unsaid(&"its answer has no list"))?;
    Ok(open
        .iter()
        .filter(|record| record["kept"] == kept)
        .map(|record| {
            let text = |name: &str| record[name].as_str().unwrap_or_default();
            format!("{} {} ({})", text("kind"), text("id"), text("mark"))
        })
        .collect())
}

/// `canon-server replaced`: the writes each move of the host left behind, and who confirmed it.
///
/// # Errors
/// When the repository's folder cannot be read.
pub fn replaced(store: &Store, repository: &Repository) -> Result<Value, StoreError> {
    let folder = store.folder(repository)?;
    let confirmations = tags(&folder, CONFIRMED)?;
    let mut report = Vec::new();
    for (kept, facts) in tags(&folder, REPLACED)? {
        let by = facts["by"].as_str().unwrap_or_default();
        let listed = Git::new(
            &folder,
            [
                "log",
                &format!("--grep=^{OPERATION}: "),
                "--format=%s%x09%an%x09%(trailers:key=Canon-Session,valueonly,separator=%x2C)%x09%cI",
                &kept,
                &format!("^{by}"),
                "--",
            ],
        )
        .text()?;
        let writes: Vec<Value> = listed
            .lines()
            .map(|line| {
                let mut parts = line.split('\t');
                let mut next = || parts.next().unwrap_or_default().to_string();
                json!({"operation": next(), "actor": next(), "session": next(), "at": next()})
            })
            .collect();
        let confirmation = confirmations.iter().find(|(held, _)| *held == kept);
        report.push(json!({
            "kept": kept,
            "noticedAt": facts["at"],
            "writes": writes,
            "confirmed": confirmation.map(|(_, facts)| facts),
        }));
    }
    Ok(json!({"repository": repository.to_string(), "replaced": report}))
}
