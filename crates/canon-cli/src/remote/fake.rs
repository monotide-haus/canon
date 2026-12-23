//! A canon server in this process, for `atip check` only: the build with the `remote-fake` feature answers the server's
//! operations here when `CANON_REMOTE=fake`, so a checker can preview and commit `remote enable`, `remote disable` and
//! `remote archive` with no Forgejo and no network. A release build has none of this module, and the variable then
//! changes nothing.
//!
//! Its state is under `$HOME/.canon-remote-fake/`: each records repository a bare git repository `<owner>/<name>.git`
//! whose path is its `gitUrl`, and `<owner>/<name>.archived` once archived. It takes one Forgejo token, [`OWNER_TOKEN`],
//! as an owner of every organization, and gives the CI account a token for a repository that exists.

use std::path::{Path, PathBuf};

use canon_model::remote;
use canon_store::git::GitCall;
use serde_json::{json, Value};

use super::server::Auth;

/// The variable, and its value, that put this server in place of the one canon.yaml names.
pub const SELECT: (&str, &str) = ("CANON_REMOTE", "fake");

/// The Forgejo token the fake takes as an owner's.
pub const OWNER_TOKEN: &str = "canon-remote-fake-owner";

/// The version the fake answers in `server.get`; the release check looks for these bytes and fails a binary that has them.
pub const VERSION: &str = "canon-remote-fake";

/// The answer of the fake to one call, as the server's envelope; `None` when `CANON_REMOTE` does not select it.
pub fn answer(method: &str, path: &str, auth: Auth<'_>, body: Option<&Value>) -> Option<Value> {
    if std::env::var(SELECT.0).ok().as_deref() != Some(SELECT.1) {
        return None;
    }
    let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) else {
        return Some(failure(
            "UPSTREAM_UNAVAILABLE",
            "the fake canon server keeps its repositories under HOME, and HOME is not set",
        ));
    };
    let state = PathBuf::from(home).join(".canon-remote-fake");
    Some(match route(&state, method, path, auth, body) {
        Ok(data) => json!({"ok": true, "data": data}),
        Err(error) => json!({"ok": false, "error": error}),
    })
}

fn failure(code: &str, message: &str) -> Value {
    json!({"ok": false, "error": {"code": code, "message": message}})
}

fn error(code: &str, message: impl Into<String>) -> Value {
    json!({"code": code, "message": message.into()})
}

fn route(
    state: &Path,
    method: &str,
    path: &str,
    auth: Auth<'_>,
    body: Option<&Value>,
) -> Result<Value, Value> {
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match (method, parts.as_slice()) {
        ("GET", ["server"]) => Ok(
            json!({"id": "server", "version": VERSION, "layout": [remote::LAYOUT], "surface": remote::SURFACE, "forgejoVersion": VERSION}),
        ),
        ("GET", ["repositories", id]) => {
            owner(auth)?;
            describe(state, id)
        }
        ("POST", ["repositories", id, "archive"]) => {
            owner(auth)?;
            let (dir, _) = located(state, id)?;
            std::fs::write(dir.with_extension("archived"), b"")
                .map_err(|e| error("UPSTREAM_UNAVAILABLE", format!("cannot archive {id}: {e}")))?;
            Ok(json!({"id": id, "archived": true}))
        }
        ("POST", ["tokens"]) => {
            let body = body.cloned().unwrap_or_default();
            let id = body["repository"].as_str().unwrap_or_default();
            match (auth, body["defaultBranch"].as_str()) {
                (Auth::Forgejo(_), Some(branch)) => {
                    owner(auth)?;
                    bootstrap(state, id, branch)?;
                }
                (Auth::Forgejo(_) | Auth::Bearer(_), _) => {
                    if !matches!(auth, Auth::Bearer(_)) {
                        owner(auth)?;
                    }
                    located(state, id)?;
                }
                (Auth::None, _) => {
                    return Err(error(
                        "AUTHENTICATION_REQUIRED",
                        "tokens.create takes a Forgejo token or a CI identity",
                    ))
                }
            }
            let expires = chrono::Utc::now() + chrono::Duration::hours(1);
            Ok(
                json!({"id": "canon-remote-fake-ci", "token": "canon-remote-fake-ci", "account": "canon-ci", "repository": id, "expiresAt": expires.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)}),
            )
        }
        _ => Err(error(
            "OPERATION_NOT_FOUND",
            format!("the fake canon server has no {method} {path}"),
        )),
    }
}

fn owner(auth: Auth<'_>) -> Result<(), Value> {
    match auth {
        Auth::Forgejo(OWNER_TOKEN) => Ok(()),
        _ => Err(error(
            "AUTHENTICATION_REQUIRED",
            "the fake canon server takes only its owner token",
        )),
    }
}

/// The bare repository of `id`, and its owner and name.
fn located(state: &Path, id: &str) -> Result<(PathBuf, (String, String)), Value> {
    let (owner, name) = remote::parse_repository_id(id).ok_or_else(|| {
        error(
            "REPOSITORY_NOT_FOUND",
            format!("{id} is not a repository id"),
        )
    })?;
    let dir = state.join(owner).join(format!("{name}.git"));
    if !dir.is_dir() {
        return Err(error(
            "REPOSITORY_NOT_FOUND",
            format!("{id} has no records repository"),
        ));
    }
    Ok((dir, (owner.to_string(), name.to_string())))
}

fn describe(state: &Path, id: &str) -> Result<Value, Value> {
    let (dir, _) = located(state, id)?;
    let git = |args: &[&str]| {
        GitCall::new(&dir)
            .args(args)
            .run()
            .map(|output| output.stdout_trimmed())
    };
    let branch = git(&["symbolic-ref", "--short", "HEAD"]).unwrap_or_default();
    let exists = git(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("refs/heads/{branch}"),
    ])
    .is_ok();
    Ok(json!({
        "id": id,
        "defaultBranch": branch,
        "layout": exists.then_some(remote::LAYOUT),
        "exists": exists,
        "protections": {"default": true, "progress": true, "records": true},
        "gitUrl": dir.display().to_string(),
        "archived": dir.with_extension("archived").exists(),
    }))
}

/// The records repository of `id` with the layout file as the first commit of `branch`, as the server's bootstrap
/// makes it; an existing one is kept.
fn bootstrap(state: &Path, id: &str, branch: &str) -> Result<(), Value> {
    let (owner, name) = remote::parse_repository_id(id).ok_or_else(|| {
        error(
            "REPOSITORY_NOT_FOUND",
            format!("{id} is not a repository id"),
        )
    })?;
    let dir = state.join(owner).join(format!("{name}.git"));
    if dir.is_dir() {
        return Ok(());
    }
    let upstream = |e: canon_store::git::GitError| {
        error("UPSTREAM_UNAVAILABLE", format!("cannot make {id}: {e}"))
    };
    std::fs::create_dir_all(&dir)
        .map_err(|e| error("UPSTREAM_UNAVAILABLE", format!("cannot make {id}: {e}")))?;
    let git = |args: &[&str], stdin: &[u8]| {
        GitCall::new(&dir)
            .args(args)
            .stdin(stdin)
            .run()
            .map(|output| output.stdout_trimmed())
            .map_err(upstream)
    };
    git(
        &[
            "init",
            "--quiet",
            "--bare",
            &format!("--initial-branch={branch}"),
        ],
        b"",
    )?;
    let blob = git(
        &["hash-object", "-w", "--stdin"],
        remote::LAYOUT_JSON.as_bytes(),
    )?;
    let tree = git(
        &["mktree"],
        format!("100644 blob {blob}\t{}\n", remote::LAYOUT_FILE).as_bytes(),
    )?;
    let commit = git(
        &[
            "-c",
            "user.name=canon-server",
            "-c",
            "user.email=canon-server@example.invalid",
            "commit-tree",
            &tree,
            "-m",
            "canon: records repository, layout 1",
        ],
        b"",
    )?;
    git(
        &["update-ref", &format!("refs/heads/{branch}"), &commit],
        b"",
    )?;
    Ok(())
}
