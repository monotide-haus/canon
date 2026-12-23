//! Short values (ATIP-0056): in the text canon shows, a hash is its first eight hex digits, without `sha256:`, and an id
//! (a ULID) is the first eight hex of the SHA-256 of its characters. Records and the values of `--json` keep the long
//! value. A short one only finds it, and every comparison is long against long. Nothing is stored. Two long values stay
//! whole in text: a plan digest, which there is nothing to find in (a preview writes nothing), and what a command for git
//! takes.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::cli_error::CliError;

const LEN: usize = 8;
const PREFIX: &str = "sha256:";

/// The arguments of an operation that find a record by its id.
const ID_ARGUMENTS: &[(&str, &[&str])] = &[
    ("context-packs.get", &["id"]),
    ("context-packs.verify", &["id"]),
    ("evidence.add", &["run"]),
    ("evidence.add-all", &["run"]),
    ("evidence.approval-payload", &["run"]),
    ("evidence.audit", &["run"]),
    ("findings.create", &["review"]),
    ("findings.settle", &["review"]),
    ("ingest-records", &["run"]),
    ("runs.create", &["parentRun"]),
    ("runs.end", &["id"]),
    ("strategies.approval-payload", &["id"]),
    ("strategies.promote", &["id"]),
    ("strategies.rollback", &["id"]),
    ("trace", &["trace"]),
    ("workflows.done", &["evidence", "from"]),
    ("workflows.verify", &["evidence"]),
];

/// The short form of the id `id`, all of it: a text shows its first eight digits.
#[must_use]
pub fn of_id(id: &str) -> String {
    format!("{:x}", Sha256::digest(id.to_ascii_uppercase()))
}

/// The first eight hex digits of the hash `long` (`sha256:<hex>` or bare hex).
#[must_use]
pub fn of_hash(long: &str) -> &str {
    let hex = long.strip_prefix(PREFIX).unwrap_or(long);
    hex.get(..LEN).unwrap_or(hex)
}

fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_hash(run: &str) -> bool {
    (40..=64).contains(&run.len()) && is_hex(run)
}

fn is_ulid(run: &[u8]) -> bool {
    run.len() == 26
        && (b'0'..=b'7').contains(&run[0])
        && run.iter().all(|b| {
            b.is_ascii_alphanumeric()
                && !matches!(b.to_ascii_uppercase(), b'I' | b'L' | b'O' | b'U')
        })
}

/// Whether `given` is written as a digest: `sha256:…`, or the short form.
pub(crate) fn is_digest(given: &str) -> bool {
    given.starts_with(PREFIX) || ((LEN..64).contains(&given.len()) && is_hex(given))
}

/// `text` as canon shows it: every long value in it short. In `--json` mode the text is left as it is.
#[must_use]
pub fn text(text: &str) -> Cow<'_, str> {
    if atip::json_mode() {
        Cow::Borrowed(text)
    } else {
        shorten(text)
    }
}

/// What the crate's print macros write: `args` as canon shows it.
#[must_use]
pub fn of_args(args: std::fmt::Arguments<'_>) -> String {
    let said = args.to_string();
    let short = match text(&said) {
        Cow::Owned(short) => Some(short),
        Cow::Borrowed(_) => None,
    };
    short.unwrap_or(said)
}

/// A long value in a text: where it stands, what it is, and all of its short form.
struct Found {
    at: Range<usize>,
    long: String,
    short: String,
}

/// Whether the hash that follows `before` is given whole: a plan digest, or an argument of a git command.
fn kept_whole(before: &str) -> bool {
    let label = before.trim_end_matches([' ', '`', '=', ':', '\'', '"']);
    label.ends_with("plan-digest")
        || label.ends_with("planDigest")
        || label.ends_with("plan digest")
        || before
            .rsplit_once('`')
            .is_some_and(|(_, open)| open.starts_with("git "))
}

/// Whether the value at `at` stands on its own: not a part of a path, a file name or a longer name.
fn stands_alone(text: &str, at: &Range<usize>) -> bool {
    let mut before = text[..at.start].bytes().rev();
    let inside_before = match before.next() {
        Some(b'/' | b'\\' | b'_' | b'-') => true,
        // `name.<value>`, and not the `..` of a range.
        Some(b'.') => before.next().is_some_and(|b| b.is_ascii_alphanumeric()),
        _ => false,
    };
    let mut after = text[at.end..].bytes();
    let inside_after = match after.next() {
        Some(b'/' | b'_' | b'-') => true,
        Some(b'.') => after.next().is_some_and(|b| b.is_ascii_alphanumeric()),
        _ => false,
    };
    !inside_before && !inside_after
}

fn find(text: &str) -> Vec<Found> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut end = 0;
    while let Some(skip) = bytes[end..].iter().position(u8::is_ascii_alphanumeric) {
        let start = end + skip;
        end = bytes[start..]
            .iter()
            .position(|b| !b.is_ascii_alphanumeric())
            .map_or(bytes.len(), |length| start + length);
        let run = &text[start..end];
        if is_hash(run) {
            let from = if text[..start].ends_with(PREFIX) {
                start - PREFIX.len()
            } else {
                start
            };
            if stands_alone(text, &(from..end)) && !kept_whole(&text[..from]) {
                let hex = run.to_ascii_lowercase();
                found.push(Found {
                    at: from..end,
                    long: hex.clone(),
                    short: hex,
                });
            }
        } else if is_ulid(run.as_bytes()) && stands_alone(text, &(start..end)) {
            // A session id is the name its harness gave it, and is given back whole.
            let named = text[..start].trim_end_matches([' ', '`', '=', ':']);
            if !named.ends_with("session") {
                found.push(Found {
                    at: start..end,
                    long: run.to_ascii_uppercase(),
                    short: of_id(run),
                });
            }
        }
    }
    found
}

/// The number of digits of `short` that tell it from every other of `others`: eight, or more where two begin alike.
fn telling<'a>(short: &str, others: impl Iterator<Item = &'a str>) -> usize {
    others.fold(LEN, |length, other| {
        let alike = short
            .bytes()
            .zip(other.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        length.max((alike + 1).min(short.len()))
    })
}

fn shorten(text: &str) -> Cow<'_, str> {
    let found = find(text);
    if found.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for value in &found {
        let others = found
            .iter()
            .filter(|other| other.long != value.long)
            .map(|other| other.short.as_str());
        out.push_str(&text[last..value.at.start]);
        out.push_str(&value.short[..telling(&value.short, others)]);
        last = value.at.end;
    }
    out.push_str(&text[last..]);
    Cow::Owned(out)
}

/// Every ULID written in a file under `dir`, the blobs and the derived index apart.
#[must_use]
pub fn ids_under(dir: &Path) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if !matches!(entry.file_name().to_str(), Some("artifacts" | "index")) {
                    dirs.push(path);
                }
                continue;
            }
            let mut bytes = entry.file_name().into_encoded_bytes();
            bytes.push(b'\n');
            bytes.extend(std::fs::read(&path).unwrap_or_default());
            for run in bytes.split(|b| !b.is_ascii_alphanumeric()) {
                // A run longer than an id is read at every place one may stand: a database packs its fields.
                ids.extend(
                    run.windows(26)
                        .filter(|window| is_ulid(window))
                        .filter_map(|window| std::str::from_utf8(window).ok())
                        .map(str::to_ascii_uppercase),
                );
            }
        }
    }
    ids
}

/// The long values of the records of `repo` whose short form begins with `given`.
fn matching(repo: &Path, pack: bool, given: &str) -> Vec<(String, String)> {
    let digits = given
        .strip_prefix(PREFIX)
        .unwrap_or(given)
        .to_ascii_lowercase();
    let all: Vec<(String, String)> = if pack {
        let dir = repo
            .join(crate::context_pack::CONTEXT_PACK_DIR)
            .join("manifests");
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let long = name.strip_suffix(".json")?;
                let hex = long.strip_prefix(PREFIX)?.to_string();
                Some((long.to_string(), hex))
            })
            .collect()
    } else {
        ids_under(&repo.join(".canon"))
            .into_iter()
            .map(|id| {
                let short = of_id(&id);
                (id, short)
            })
            .collect()
    };
    all.into_iter()
        .filter(|(_, short)| short.starts_with(&digits))
        .collect()
}

/// Puts the long id in place of `value` where it is a short number of the argument `name`.
fn expand_one(repo: &Path, operation: &str, name: &str, value: &mut Value) -> Result<(), CliError> {
    let Some(given) = value.as_str() else {
        return Ok(());
    };
    let pack = operation.starts_with("context-packs.");
    let short = if pack {
        is_digest(given) && given.len() < PREFIX.len() + 64
    } else {
        // A ULID is 26 characters, so a text of that length is a long id.
        (LEN..=64).contains(&given.len()) && given.len() != 26 && is_hex(given)
    };
    if !short {
        return Ok(());
    }
    let found = matching(repo, pack, given);
    match found.as_slice() {
        [(long, _)] => *value = Value::from(long.as_str()),
        // A step's evidence may be a path or a command, and `trace` takes a commit too.
        [] if name == "evidence" || name == "trace" => {}
        [] => {
            return Err(refuse(
                name,
                format!("no record of this repository has the short number `{given}`"),
            ))
        }
        several => {
            let candidates: Vec<&str> = several
                .iter()
                .map(|(long, short)| {
                    let others = several
                        .iter()
                        .filter(|(other, _)| other != long)
                        .map(|(_, other)| other.as_str());
                    &short[..telling(short, others)]
                })
                .collect();
            return Err(refuse(
                name,
                format!(
                    "`{given}` names {} records: {}",
                    several.len(),
                    candidates.join(", ")
                ),
            )
            .expected(candidates.iter().copied()));
        }
    }
    Ok(())
}

fn refuse(name: &str, message: String) -> CliError {
    crate::cli_error::refused("INPUT_INVALID", message)
        .reason("INVALID_VALUE")
        .field(format!("/{name}"))
        .hint(atip::Hint::text(
            "give more digits of the number, or the long id (`--json` answers hold it)",
        ))
}

/// Puts the long ids in place of the short numbers `request` gives for `operation`.
pub(crate) fn expand(operation: &str, request: &mut atip::input::Request) -> Result<(), CliError> {
    let Some((_, names)) = ID_ARGUMENTS.iter().find(|(of, _)| *of == operation) else {
        return Ok(());
    };
    let repo = match request.arguments.get("repo").and_then(Value::as_str) {
        None => crate::context::discover_repo_root(),
        Some(dir) => crate::context::resolve_repo_root(Path::new(dir)),
    };
    for name in *names {
        match request.arguments.get_mut(*name) {
            Some(Value::Array(values)) => {
                for value in values {
                    expand_one(&repo, operation, name, value)?;
                }
            }
            Some(value) => expand_one(&repo, operation, name, value)?,
            None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "sha256:be4de02cd338aa0f4c1a4c1b2c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f";

    #[test]
    fn a_hash_and_an_id_are_shown_short_and_a_path_and_a_session_whole() {
        assert_eq!(
            shorten(&format!(
                "(brief {DIGEST}), review 01MAHRTKSYFPGMJBTW981AQCCK; --digest a={DIGEST}."
            )),
            "(brief be4de02c), review 5ad569a6; --digest a=be4de02c."
        );
        let plan = format!("canon ledger compact --commit --plan-digest={DIGEST}");
        let digest = format!("planDigest {DIGEST}; nothing written");
        let whole = [
            plan.as_str(),
            digest.as_str(),
            "run `git fetch <remote> be4de02cd338aa0f4c1a4c1b2c5d6e7f8091a2b3` and preview again",
            ".canon/artifacts/sha256/be4de02cd338aa0f4c1a4c1b2c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f",
            "kind=review/01MAHRTKSYFPGMJBTW981AQCCK_0a1b2c3d.json",
            "--session 01MAHRTKSYFPGMJBTW981AQCCK",
            "session:01MAHRTKSYFPGMJBTW981AQCCK#3",
        ];
        for text in whole {
            assert_eq!(shorten(text), text);
        }
    }

    #[test]
    fn two_hashes_that_begin_alike_are_shown_until_they_differ() {
        let first = format!("aaaaaaaaaa1{}", "0".repeat(29));
        let second = format!("aaaaaaaaaa2{}", "0".repeat(29));
        assert_eq!(
            shorten(&format!("{first}..{second}")),
            "aaaaaaaaaa1..aaaaaaaaaa2"
        );
    }
}
