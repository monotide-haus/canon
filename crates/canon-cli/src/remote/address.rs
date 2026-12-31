//! Which canon server and which of its repositories a command works on: `--server` and `--repository`, else
//! `CANON_SERVER` and `CANON_REPOSITORY`, else the `remote:` block of the nearest `canon.yaml`, each of the two on its own.
//! With neither the command works on the files here (local mode); with one of the two it is refused. Git is never asked.
//!
//! The two options say where a request goes, not what it asks, so they are no argument of any operation: [`take`] takes
//! them out of the command line before it is parsed. `login` and `logout`, which are about a server, declare their own.

use std::ffi::OsString;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use crate::cli_error::{CliError, refused};

/// The environment variable that names the server.
pub const SERVER_ENV: &str = "CANON_SERVER";
/// The environment variable that names the repository.
pub const REPOSITORY_ENV: &str = "CANON_REPOSITORY";
/// What a canon server sets for the canon it runs, which works on the folder it is given and never asks a server.
const SERVED_ENV: [&str; 2] = ["CANON_CODE_COMMIT", "CANON_RECORDS_REF"];

/// A repository on a canon server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// The server's URL, without a trailing `/`.
    pub server: String,
    /// `<owner>/<name>`.
    pub repository: String,
}

/// The values of `--server` and `--repository` of this command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Given {
    server: Option<String>,
    repository: Option<String>,
}

static GIVEN: Mutex<Given> = Mutex::new(Given {
    server: None,
    repository: None,
});

fn given() -> Given {
    GIVEN.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// `args` (program first) without `--server` and `--repository` and their values, which are kept for [`resolve`]. Words
/// after `--` are operands and stay.
///
/// # Errors
/// `INPUT_INVALID` (`SYNTAX`) for an option without its value or given twice.
pub fn take(args: Vec<OsString>) -> Result<Vec<OsString>, CliError> {
    let command = args
        .iter()
        .skip(1)
        .find(|word| !word.to_string_lossy().starts_with('-'));
    if command.is_some_and(|word| word == "login" || word == "logout") {
        return Ok(args);
    }
    let mut found = Given::default();
    let mut kept = Vec::with_capacity(args.len());
    let mut words = args.into_iter();
    while let Some(word) = words.next() {
        if word == "--" {
            kept.push(word);
            kept.extend(words);
            break;
        }
        let text = word.to_string_lossy().into_owned();
        let (name, value) = match text.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (text.as_str(), None),
        };
        let slot = match name {
            "--server" => &mut found.server,
            "--repository" => &mut found.repository,
            _ => {
                kept.push(word);
                continue;
            }
        };
        let syntax = |what: &str| {
            refused("INPUT_INVALID", format!("`{name}` {what}"))
                .reason("SYNTAX")
                .field("")
        };
        if slot.is_some() {
            return Err(syntax("is given twice"));
        }
        let value = value
            .or_else(|| words.next().map(|next| next.to_string_lossy().into_owned()))
            .filter(|value| !value.trim().is_empty() && !value.starts_with("--"));
        *slot = Some(value.ok_or_else(|| syntax("needs a value"))?);
    }
    *GIVEN.lock().unwrap_or_else(PoisonError::into_inner) = found;
    Ok(kept)
}

/// Hands what [`take`] took to `command`, a canon that runs elements of this one's batch.
pub fn pass_on(command: &mut std::process::Command) {
    let given = given();
    for (name, value) in [
        (SERVER_ENV, given.server),
        (REPOSITORY_ENV, given.repository),
    ] {
        if let Some(value) = value {
            command.env(name, value);
        }
    }
}

/// A server URL as canon keys it: `http://` or `https://` with a host, without a trailing `/`.
pub fn server_url(text: &str) -> Option<String> {
    let url = text.trim().trim_end_matches('/');
    let host = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    // a user or a query in the URL would be a secret in every message and in the credentials file's key
    let plain = !host.is_empty()
        && !host.starts_with('/')
        && !host.contains(|c: char| c.is_whitespace() || matches!(c, '@' | '?' | '#'));
    plain.then(|| url.to_string())
}

pub(crate) fn repository_name(text: &str) -> Option<String> {
    let text = text.trim();
    let (owner, name) = text.split_once('/')?;
    let valid = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (valid(owner) && valid(name)).then(|| text.to_string())
}

/// The value of the environment variable `name`, blank as unset.
fn variable(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

const SERVER_FORM: &str = "the URL of a canon server, https://<host>";
const REPOSITORY_FORM: &str = "a repository name, <owner>/<name>";

/// The refusal of a `remote:` block that is no pointer.
fn invalid_pointer(what: &str) -> CliError {
    refused("CONFIG_INVALID", format!("canon.yaml `remote:` {what}"))
        .reason("STORAGE")
        .hint(atip::Hint::text(
            "write `remote:` with `url: https://<host>` and `repository: <owner>/<name>`, and nothing else in it",
        ))
}

/// The `remote:` block of the `canon.yaml` text `text`: `None` when it has none. A text that does not parse has none
/// here: the readers of the file refuse it.
fn pointer(text: &str) -> Result<Option<Address>, CliError> {
    let Ok(document) = serde_yaml::from_str::<serde_yaml::Value>(text) else {
        return Ok(None);
    };
    let Some(block) = document.get("remote") else {
        return Ok(None);
    };
    let block = block
        .as_mapping()
        .ok_or_else(|| invalid_pointer("is not a mapping of `url` and `repository`"))?;
    if let Some(other) = block
        .keys()
        .find(|key| !matches!(key.as_str(), Some("url" | "repository")))
    {
        return Err(invalid_pointer(&format!(
            "has the key `{}`, which it does not take",
            other.as_str().unwrap_or("?")
        )));
    }
    let text_of = |key: &str| block.get(key).and_then(serde_yaml::Value::as_str);
    let server = text_of("url")
        .and_then(server_url)
        .ok_or_else(|| invalid_pointer(&format!("needs `url`, {SERVER_FORM}")))?;
    let repository = text_of("repository")
        .and_then(repository_name)
        .ok_or_else(|| invalid_pointer(&format!("needs `repository`, {REPOSITORY_FORM}")))?;
    Ok(Some(Address { server, repository }))
}

/// Whether the `canon.yaml` of `root` itself says that the records are on a canon server; what one command line or the
/// environment names does not count.
pub fn points(root: &Path) -> bool {
    std::fs::read_to_string(root.join("canon.yaml"))
        .is_ok_and(|config| !asks_for_old_mode(&config) && matches!(pointer(&config), Ok(Some(_))))
}

/// The refusal of a folder that still holds the local copy of the remote mode before 0.63: that copy may hold records no
/// server ever got, so canon neither uses, hides nor removes it.
fn refuse_old_copy(root: &Path) -> Result<(), CliError> {
    let copy = root.join(".canon");
    if std::fs::symlink_metadata(copy.join(".git")).is_err() {
        return Ok(());
    }
    let shown = copy.display();
    Err(refused(
        "REMOTE_COPY_CONFLICT",
        format!("`{shown}` is a local copy of records that canon's remote mode before 0.63 made, and it may hold records that never reached a server; nothing was sent, and nothing in it was touched"),
    )
    .hint(atip::Hint::text(format!(
        "the records are the files under `{shown}` and the commits of `{shown}/.git`. `git -C {shown} status` and `git -C {shown} log --branches --not --remotes` show the ones only this folder has: commit them and push them to the old git host, because `canon-server import --repository <owner>/<name> --records <git url>` reads that host and not this folder. Once the server has them, move `{shown}` out of this folder and run the command again"
    ))))
}

/// Whether the `canon.yaml` text `text` asks for the remote mode before 0.63 (`storage.mode: remote`).
fn asks_for_old_mode(text: &str) -> bool {
    // most files do not hold the word, and are parsed by the command alone
    text.contains("remote")
        && serde_yaml::from_str::<serde_yaml::Value>(text)
            .is_ok_and(|document| document["storage"]["mode"] == "remote")
}

/// The refusal of a folder of the remote mode before 0.63 that still holds its local copy: no command works on it.
///
/// # Errors
/// `REMOTE_COPY_CONFLICT` for such a folder.
pub fn refuse_old_mode(root: &Path) -> Result<(), CliError> {
    let config = std::fs::read_to_string(root.join("canon.yaml")).unwrap_or_default();
    if asks_for_old_mode(&config) {
        refuse_old_copy(root)
    } else {
        Ok(())
    }
}

/// The address the command works on, `None` for local mode. `root` is the folder whose `canon.yaml` is read: `--repo`,
/// else the nearest ancestor of the current directory that has one.
///
/// # Errors
/// `REMOTE_SETTINGS_REQUIRED` with one of the two, or for an option or variable that is no server or repository;
/// `CONFIG_INVALID` for a `remote:` block that is no pointer; `REMOTE_COPY_CONFLICT` for a folder with an old copy.
pub fn resolve(root: &Path) -> Result<Option<Address>, CliError> {
    if SERVED_ENV
        .iter()
        .any(|name| std::env::var_os(name).is_some())
    {
        return Ok(None);
    }
    let given = given();
    let named = |option: Option<String>, flag: &str, name: &str| {
        option
            .map(|value| (value, flag.to_string()))
            .or_else(|| variable(name).map(|value| (value, name.to_string())))
    };
    let server = named(given.server, "--server", SERVER_ENV);
    let repository = named(given.repository, "--repository", REPOSITORY_ENV);
    let config = std::fs::read_to_string(root.join("canon.yaml")).unwrap_or_default();
    let old_mode = asks_for_old_mode(&config);
    let points = !old_mode
        && config.contains("remote")
        && serde_yaml::from_str::<serde_yaml::Value>(&config)
            .is_ok_and(|document| document.get("remote").is_some());
    if server.is_none() && repository.is_none() && !points && !old_mode {
        return Ok(None);
    }
    refuse_old_copy(root)?;
    let checked =
        |found: Option<(String, String)>, read: fn(&str) -> Option<String>, form: &str| {
            found
                .map(|(value, source)| {
                    read(&value).ok_or_else(|| {
                        refused(
                            "REMOTE_SETTINGS_REQUIRED",
                            format!("the value of `{source}` is not {form}"),
                        )
                    })
                })
                .transpose()
        };
    let server = checked(server, server_url, SERVER_FORM)?;
    let repository = checked(repository, repository_name, REPOSITORY_FORM)?;
    let (server, repository) = match (server, repository) {
        (Some(server), Some(repository)) => (Some(server), Some(repository)),
        _ if old_mode => {
            return Err(refused(
                "CONFIG_INVALID",
                "canon.yaml asks for the remote mode before 0.63 (`storage.mode: remote`), which canon no longer has",
            )
            .reason("STORAGE")
            .hint(atip::Hint::text(
                "take `storage.mode` out, and write `remote:` with `url: https://<host>` and `repository: <owner>/<name>`, and nothing else in it",
            )))
        }
        (server, repository) => {
            let pointer = pointer(&config)?;
            (
                server.or_else(|| pointer.as_ref().map(|found| found.server.clone())),
                repository.or_else(|| pointer.map(|found| found.repository)),
            )
        }
    };
    match (server, repository) {
        (Some(server), Some(repository)) => Ok(Some(Address { server, repository })),
        (None, _) => Err(refused(
            "REMOTE_SETTINGS_REQUIRED",
            format!(
                "a repository of a canon server is named and no server: set `--server` or `{SERVER_ENV}` to {SERVER_FORM}"
            ),
        )),
        (_, None) => Err(refused(
            "REMOTE_SETTINGS_REQUIRED",
            format!(
                "a canon server is named and no repository: set `--repository` or `{REPOSITORY_ENV}` to {REPOSITORY_FORM}, or unset the server to work on the files here"
            ),
        )),
    }
}

/// The canon server URL when a multi-repository command (`canon board --repos`) targets a server:
/// `--server`, else `CANON_SERVER`, else the `remote.url` of `canon.yaml` in `root`, without requiring
/// `--repository` or `CANON_REPOSITORY`. Returns `Ok(None)` in local mode or when running inside a server.
pub fn resolve_server(root: &Path) -> Result<Option<String>, CliError> {
    if SERVED_ENV
        .iter()
        .any(|name| std::env::var_os(name).is_some())
    {
        return Ok(None);
    }
    let given = given();
    let named = given
        .server
        .map(|value| (value, "--server".to_string()))
        .or_else(|| variable(SERVER_ENV).map(|value| (value, SERVER_ENV.to_string())));
    let config = std::fs::read_to_string(root.join("canon.yaml")).unwrap_or_default();
    let old_mode = asks_for_old_mode(&config);
    let points = !old_mode
        && config.contains("remote")
        && serde_yaml::from_str::<serde_yaml::Value>(&config)
            .is_ok_and(|document| document.get("remote").is_some());
    if named.is_none() && !points && !old_mode {
        return Ok(None);
    }
    refuse_old_copy(root)?;
    if let Some((value, source)) = named {
        let url = server_url(&value).ok_or_else(|| {
            refused(
                "REMOTE_SETTINGS_REQUIRED",
                format!("the value of `{source}` is not {SERVER_FORM}"),
            )
        })?;
        return Ok(Some(url));
    }
    if old_mode {
        return Err(refused(
            "CONFIG_INVALID",
            "canon.yaml asks for the remote mode before 0.63 (`storage.mode: remote`), which canon no longer has",
        )
        .reason("STORAGE")
        .hint(atip::Hint::text(
            "take `storage.mode` out, and write `remote:` with `url: https://<host>` and `repository: <owner>/<name>`, and nothing else in it",
        )));
    }
    Ok(pointer(&config)?.map(|found| found.server))
}

/// The server `login` and `logout` are about: `given`, else the one [`resolve`] would use in the current directory.
///
/// # Errors
/// `INPUT_INVALID` for a value that is no server URL, `REMOTE_SETTINGS_REQUIRED` when nothing names one.
pub fn server_of(given: Option<&str>) -> Result<String, CliError> {
    if let Some(given) = given {
        return server_url(given).ok_or_else(|| {
            refused("INPUT_INVALID", format!("the value is not {SERVER_FORM}"))
                .reason("INVALID_VALUE")
                .field("/server")
        });
    }
    if let Some(value) = variable(SERVER_ENV) {
        return server_url(&value).ok_or_else(|| {
            refused(
                "REMOTE_SETTINGS_REQUIRED",
                format!("the value of `{SERVER_ENV}` is not {SERVER_FORM}"),
            )
        });
    }
    let root = crate::context::discover_repo_root();
    let config = std::fs::read_to_string(root.join("canon.yaml")).unwrap_or_default();
    pointer(&config)?.map(|found| found.server).ok_or_else(|| {
        refused(
            "REMOTE_SETTINGS_REQUIRED",
            format!(
                "no canon server is named: pass `--server`, {SERVER_FORM}, or set `{SERVER_ENV}`"
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &[&str]) -> Vec<OsString> {
        line.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_two_options_leave_the_command_line_and_operands_stay() {
        let kept = take(words(&[
            "canon",
            "--server=https://c.example",
            "briefs",
            "get",
            "x",
            "--repository",
            "acme/widget",
            "--",
            "--server",
        ]))
        .expect("both have a value");
        assert_eq!(
            kept,
            words(&["canon", "briefs", "get", "x", "--", "--server"])
        );
        for line in [
            &["canon", "status", "--server"][..],
            &["canon", "status", "--server", "--json"],
            &[
                "canon",
                "status",
                "--server",
                "https://a",
                "--server",
                "https://b",
            ],
        ] {
            assert_eq!(
                take(words(line)).expect_err("refused").reason_name(),
                Some("SYNTAX"),
                "{line:?}"
            );
        }
        let login = words(&["canon", "login", "--server", "https://c.example"]);
        assert_eq!(take(login.clone()).expect("untouched"), login);
    }

    #[test]
    fn a_pointer_is_a_url_and_a_repository_and_nothing_else() {
        let found = pointer("remote: {url: 'https://c.example/', repository: acme/widget}\n");
        assert_eq!(
            found.expect("a pointer"),
            Some(Address {
                server: "https://c.example".into(),
                repository: "acme/widget".into()
            })
        );
        assert_eq!(pointer("storage: {mode: local}\n").expect("none"), None);
        for text in [
            "remote: true\n",
            "remote: {url: https://c.example}\n",
            "remote: {url: c.example, repository: acme/widget}\n",
            "remote: {url: 'https://user:secret@c.example', repository: acme/widget}\n",
            "remote: {url: https://c.example, repository: ../widget}\n",
            "remote: {url: https://c.example, repository: acme/widget, git: https://g.example}\n",
        ] {
            let error = pointer(text).expect_err(text);
            assert_eq!(error.code(), "CONFIG_INVALID", "{text}");
            assert!(!error.message().contains("secret"), "{text}");
        }
    }
}
