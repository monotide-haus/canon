//! What this work tree was shown (0.62.2): the digest `briefs get --body` printed and the digest of each `--commit`
//! preview, so that the command that needs one next does not ask the caller to copy it. The notes live in the git
//! directory, one set per work tree and never tracked. A note is a help, not a record: outside git, or where it cannot
//! be written, there is none, and canon asks for the digest as before.
//!
//! One file per value, so that sessions running at once do not overwrite each other:
//! `brief/<change>/by-<session>` (the text last shown to it), `brief/<change>/<hex>` (one empty file per text the work
//! tree was shown), `plan/<key>/by-<session>` and `plan/<key>/no-session`.

use std::path::{Path, PathBuf};

use crate::authors::{HARNESS_SESSION_ENV, SESSION_ENV};
use crate::brief_approve::sha256_hex;

const PREFIX: &str = "sha256:";

/// The session a note is kept under: `explicit` (`--session`), else `CANON_SESSION`, else the harness's own.
fn session(explicit: Option<&str>) -> Option<String> {
    explicit.map(str::to_string).or_else(|| {
        std::iter::once(SESSION_ENV)
            .chain(HARNESS_SESSION_ENV)
            .find_map(|name| {
                let value = std::env::var(name).ok()?;
                let value = value.trim();
                (!value.is_empty()).then(|| value.to_string())
            })
    })
}

fn by(session: &str) -> String {
    format!("by-{}", sha256_hex(session.as_bytes()))
}

/// `<git dir>/canon/shown/<the repo>`: two canon repos of one git work tree keep their own notes.
fn dir(repo: &Path) -> Option<PathBuf> {
    let repo = std::fs::canonicalize(repo).ok()?;
    let git = repo.ancestors().find_map(|dir| {
        let dot = dir.join(".git");
        if dot.is_dir() {
            return Some(dot);
        }
        // A linked work tree and a submodule keep a file that names the directory.
        let link = std::fs::read_to_string(&dot).ok()?;
        Some(dir.join(link.strip_prefix("gitdir:")?.trim()))
    })?;
    Some(
        git.join("canon/shown")
            .join(sha256_hex(repo.as_os_str().as_encoded_bytes())),
    )
}

/// Writes one note. A note that cannot be written is none: the command that shows something never fails for it.
fn keep(dir: &Path, name: &str, text: &str) {
    if std::fs::create_dir_all(dir).is_ok() {
        let _ = std::fs::write(dir.join(name), text);
    }
}

/// The digest a note holds; a note that does not read as one is none.
fn noted(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let hex = text.strip_prefix(PREFIX)?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(text)
}

/// Notes that the brief of `change` was shown with `digest`.
pub(crate) fn record_brief(repo: &Path, change: &str, digest: &str) {
    let (Some(dir), Some(hex)) = (dir(repo), digest.strip_prefix(PREFIX)) else {
        return;
    };
    let dir = dir.join("brief").join(change);
    keep(&dir, hex, "");
    if let Some(session) = session(None) {
        keep(&dir, &by(&session), digest);
    }
}

/// The digest of the text of `change`'s brief last shown to the session of `explicit`.
pub(crate) fn own_brief(repo: &Path, change: &str, explicit: Option<&str>) -> Option<String> {
    let session = session(explicit)?;
    noted(&dir(repo)?.join("brief").join(change).join(by(&session)))
}

/// The text a relayed approval that names no digest takes (the human may have been shown it by another session): the one
/// last shown to this session, else the only text of this change the work tree was shown. `None` where nothing was shown,
/// or different texts and none to this session: which one the person read cannot be told.
pub(crate) fn relayed_brief(repo: &Path, change: &str) -> Option<String> {
    if let Some(digest) = own_brief(repo, change, None) {
        return Some(digest);
    }
    let mut texts = std::fs::read_dir(dir(repo)?.join("brief").join(change))
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()));
    match (texts.next(), texts.next()) {
        (Some(hex), None) => Some(format!("{PREFIX}{hex}")),
        _ => None,
    }
}

/// Notes the digest of a preview of the plan `key` names (the operation and the arguments that make the plan).
pub(crate) fn record_plan(repo: &Path, key: &str, explicit: Option<&str>, digest: &str) {
    if let Some(dir) = plan_dir(repo, key) {
        keep(&dir, &previewer(explicit), digest);
    }
}

/// The digest of the last preview of `key` this session made; a caller with no session id takes the last one made
/// without one. No other session's preview counts, so no session commits a plan it was not shown.
pub(crate) fn plan(repo: &Path, key: &str, explicit: Option<&str>) -> Option<String> {
    noted(&plan_dir(repo, key)?.join(previewer(explicit)))
}

fn plan_dir(repo: &Path, key: &str) -> Option<PathBuf> {
    Some(dir(repo)?.join("plan").join(sha256_hex(key.as_bytes())))
}

fn previewer(explicit: Option<&str>) -> String {
    session(explicit).map_or_else(|| "no-session".to_string(), |session| by(&session))
}
