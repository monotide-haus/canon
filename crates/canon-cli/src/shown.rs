//! What this work tree was shown (0.62.3): the digest `briefs get --body` printed, so that the command that needs it
//! next does not ask the caller to copy it. The notes live in the git directory, one set per work tree and never tracked.
//! A note is a help, not a record: outside git, or where it cannot be written, there is none, and canon asks for the
//! digest as before.
//!
//! One file per value, so that sessions running at once do not overwrite each other:
//! `brief/<change>/by-<session>` (the text last shown to it) and `brief/<change>/<hex>` (one empty file per text the work
//! tree was shown).
//!
//! On a canon server one folder serves every caller, so the notes are kept apart by the token the caller signed in with
//! (`CANON_TOKEN_NAME`), and only a caller's own session's note stands in for a digest it did not give.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use canon_store::git::GitCall;

use crate::authors::{HARNESS_SESSION_ENV, SESSION_ENV};
use crate::brief_approve::sha256_hex;
use crate::cat_file::CatFile;
use crate::cli_error::CliError;

const PREFIX: &str = "sha256:";

/// The session a note is kept under: `explicit` (`--session`), else `CANON_SESSION`, else the harness's own.
pub(crate) fn session(explicit: Option<&str>) -> Option<String> {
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

/// The git directory of the repository around `dir`.
pub(crate) fn git_dir(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find_map(|dir| {
        let dot = dir.join(".git");
        if dot.is_dir() {
            return Some(dot);
        }
        // A linked work tree and a submodule keep a file that names the directory.
        let link = std::fs::read_to_string(&dot).ok()?;
        Some(dir.join(link.strip_prefix("gitdir:")?.trim()))
    })
}

/// `<git dir>/canon/shown/<the repo>`: two canon repos of one git work tree keep their own notes. Below it, `token-<name>`
/// for the caller of a server.
fn dir(repo: &Path) -> Option<PathBuf> {
    let repo = std::fs::canonicalize(repo).ok()?;
    let notes = git_dir(&repo)?
        .join("canon/shown")
        .join(sha256_hex(repo.as_os_str().as_encoded_bytes()));
    Some(match crate::write_log::token_name() {
        Some(token) => notes.join(format!("token-{}", sha256_hex(token.as_bytes()))),
        None => notes,
    })
}

/// Writes one note. A note that cannot be written is none: the command that shows something never fails for it.
fn keep(dir: &Path, name: &str, text: &str) -> bool {
    std::fs::create_dir_all(dir).is_ok() && std::fs::write(dir.join(name), text).is_ok()
}

/// The digest a note holds; a note that does not read as one is none.
pub(crate) fn noted(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let hex = text.strip_prefix(PREFIX)?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(text)
}

/// Notes that the brief of `change` was shown with `digest`; `false` where the work tree keeps no note of that text.
pub(crate) fn record_brief(repo: &Path, change: &str, digest: &str) -> bool {
    let (Some(dir), Some(hex)) = (dir(repo), digest.strip_prefix(PREFIX)) else {
        return false;
    };
    let dir = dir.join("brief").join(change);
    let noted = keep(&dir, hex, "");
    if let Some(session) = session(None) {
        keep(&dir, &by(&session), digest);
    }
    noted
}

/// The digest of the text of `change`'s brief last shown to the session of `explicit`.
pub(crate) fn own_brief(repo: &Path, change: &str, explicit: Option<&str>) -> Option<String> {
    let session = session(explicit)?;
    noted(&dir(repo)?.join("brief").join(change).join(by(&session)))
}

/// The text a relayed approval that names no digest takes (the human may have been shown it by another session): the one
/// last shown to this session, else the only text of this change the work tree was shown. `None` where nothing was shown,
/// or different texts and none to this session: which one the person read cannot be told. For the caller of a server, only
/// what this session was shown.
pub(crate) fn relayed_brief(repo: &Path, change: &str) -> Option<String> {
    if let Some(digest) = own_brief(repo, change, None) {
        return Some(digest);
    }
    if crate::write_log::token_name().is_some() {
        return None;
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

/// The digests of the texts of `change`'s brief this work tree was shown.
fn shown_texts(repo: &Path, change: &str) -> Vec<String> {
    dir(repo)
        .and_then(|dir| std::fs::read_dir(dir.join("brief").join(change)).ok())
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|hex| format!("{PREFIX}{hex}"))
        .collect()
}

/// The digests of the committed versions of the brief at `brief`, on every ref.
fn committed_texts(repo: &Path, brief: &Path) -> Vec<String> {
    let brief = brief.strip_prefix(repo).unwrap_or(brief);
    let Ok(log) = GitCall::new(repo)
        .args([
            "log",
            "--all",
            "-m",
            "--format=",
            "--raw",
            "--no-abbrev",
            "--",
        ])
        .args([brief])
        .run()
    else {
        return Vec::new();
    };
    // `:<old mode> <new mode> <old blob> <new blob> <status>\t<path>`: every version is the new blob of some commit.
    let blobs: BTreeSet<&str> = std::str::from_utf8(&log.stdout)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_ascii_whitespace().nth(3))
        .filter(|blob| blob.bytes().any(|b| b != b'0'))
        .collect();
    let Ok(mut objects) = CatFile::spawn(repo) else {
        return Vec::new();
    };
    blobs
        .into_iter()
        .filter_map(|blob| {
            let (_, bytes) = objects.read(blob).ok()??;
            let text = String::from_utf8(bytes).ok()?;
            Some(crate::brief_bind::bind(repo, &text).ok()?.0)
        })
        .collect()
}

/// The digest a given `--digest` names for the brief of `change` at `brief`, whose text on disk hashes `now`. A whole digest
/// names itself. A short one (eight or more hex digits, with or without `sha256:`) only finds: it counts for a text shown
/// here or committed, and the caller compares the whole digest found. One that names none matches nothing.
pub(crate) fn named(
    repo: &Path,
    change: &str,
    brief: &Path,
    given: &str,
    now: &str,
) -> Result<String, CliError> {
    let hex = given.strip_prefix(PREFIX).unwrap_or(given);
    if !(8..64).contains(&hex.len()) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(given.to_string());
    }
    pick(
        &format!("{PREFIX}{hex}"),
        now,
        shown_texts(repo, change),
        || committed_texts(repo, brief),
    )
}

/// The one text `given` begins among those `shown`, else among the `committed` ones, the text `now` on disk counted beside
/// them. Several are refused, and so is `now` when nothing shown or committed is it.
fn pick(
    given: &str,
    now: &str,
    shown: Vec<String>,
    committed: impl FnOnce() -> Vec<String>,
) -> Result<String, CliError> {
    let begins = |digest: &str| {
        digest
            .get(..given.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(given))
    };
    let mut known: BTreeSet<String> = shown.into_iter().filter(|digest| begins(digest)).collect();
    if known.is_empty() {
        known = committed()
            .into_iter()
            .filter(|digest| begins(digest))
            .collect();
    }
    let on_disk = begins(now);
    if known.is_empty() {
        return if on_disk {
            Err(refuse(format!(
                "`{given}` names only the text now on disk, which is neither committed nor shown here: show it with `canon briefs get <change> --body`, or give the whole digest"
            )))
        } else {
            Ok(given.to_string())
        };
    }
    if on_disk {
        known.insert(now.to_string());
    }
    match (known.pop_first(), known.is_empty()) {
        (Some(only), true) => Ok(only),
        (first, _) => {
            let several: Vec<String> = first.into_iter().chain(known).collect();
            let message = format!(
                "`{given}` names {} texts of this brief ({}): give more digits, or the whole digest",
                several.len(),
                several.join(", ")
            );
            Err(refuse(message).expected(several.iter().map(String::as_str)))
        }
    }
}

fn refuse(message: String) -> CliError {
    crate::cli_error::refused("INPUT_INVALID", message)
        .reason("INVALID_VALUE")
        .field("/digest")
        .hint(atip::Hint::text("copy the `digest:` line `canon briefs get <change> --body` prints for the text you read"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two digests that share their first ten digits, as two texts made to share a head would.
    fn twins() -> (String, String) {
        let head = "sha256:aaaaaaaaaa";
        (
            format!("{head}1{}", "0".repeat(53)),
            format!("{head}2{}", "0".repeat(53)),
        )
    }

    #[test]
    fn a_short_digest_never_passes_an_unread_text_for_the_one_read() {
        let (read, on_disk) = twins();
        let head = &read[..PREFIX.len() + 8];
        let pick_with = |shown: &[&String], committed: &[&String], given: &str| {
            let owned =
                |texts: &[&String]| texts.iter().map(|text| (*text).clone()).collect::<Vec<_>>();
            pick(given, &on_disk, owned(shown), || owned(committed))
                .map_err(|error| error.code().to_string())
        };
        // Shown or committed, then edited into a text with the same head: several, not the edit.
        assert_eq!(
            pick_with(&[&read], &[], head),
            Err("INPUT_INVALID".to_string())
        );
        assert_eq!(
            pick_with(&[], &[&read], head),
            Err("INPUT_INVALID".to_string())
        );
        // Neither shown nor committed: the text on disk alone is not found by a short digest.
        assert_eq!(pick_with(&[], &[], head), Err("INPUT_INVALID".to_string()));
        // Shown, or committed: found.
        assert_eq!(pick_with(&[&on_disk], &[], head), Ok(on_disk.clone()));
        assert_eq!(pick_with(&[], &[&on_disk], head), Ok(on_disk.clone()));
        // More digits tell the two apart, and the one read is then compared as stale.
        assert_eq!(
            pick_with(&[&read], &[], &read[..PREFIX.len() + 11]),
            Ok(read.clone())
        );
    }
}
