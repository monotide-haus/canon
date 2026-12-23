//! The tokens canon keeps for canon servers: `canon/credentials.json` in the user's configuration directory
//! (`XDG_CONFIG_HOME`, else `~/.config`), mode 0600, one token per server URL. canon reads a token from nowhere else.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::cli_error::{refused, CliError};

/// The file under the configuration directory.
const FILE: &str = "canon/credentials.json";

/// The credentials file, `None` when neither `XDG_CONFIG_HOME` nor `HOME` names a directory.
fn path() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let base = set("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join(FILE))
}

/// The kept tokens: none when there is no file; an error for a file that cannot be read or is not the file canon writes,
/// so that a write never drops the other servers' tokens.
fn load() -> std::io::Result<BTreeMap<String, String>> {
    let Some(file) = path() else {
        return Ok(BTreeMap::new());
    };
    match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str(&text).map_err(|_hidden| {
            // the parser's message can repeat a piece of the file
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "it is not a credentials file canon wrote",
            )
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error),
    }
}

fn store(entries: &BTreeMap<String, String>) -> std::io::Result<()> {
    let file = path().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "neither XDG_CONFIG_HOME nor HOME is set",
        )
    })?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(entries).map_err(std::io::Error::other)? + "\n";
    // a file of this process alone, made new so that it has mode 0600 whatever a leftover had
    let temp = file.with_extension(format!("json.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600)
    };
    let written = (|| {
        use std::io::Write as _;
        let mut out = options.open(&temp)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        std::fs::rename(&temp, &file)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// The token kept for `server`, a URL as [`super::address::server_url`] writes it; `None` for none.
///
/// # Errors
/// `REMOTE_CREDENTIALS_INVALID` for a file that does not read.
pub fn token(server: &str) -> Result<Option<String>, CliError> {
    let mut tokens = load().map_err(|error| {
        refused(
            "REMOTE_CREDENTIALS_INVALID",
            format!("cannot read {}: {error}", shown()),
        )
    })?;
    Ok(tokens.remove(server))
}

/// Keeps `token` for `server`, replacing what was kept; whether it was kept already.
///
/// # Errors
/// When the file cannot be read or written.
pub fn keep(server: &str, token: &str) -> std::io::Result<bool> {
    let mut tokens = load()?;
    if tokens.get(server).is_some_and(|kept| kept == token) {
        return Ok(true);
    }
    tokens.insert(server.to_string(), token.to_string());
    store(&tokens)?;
    Ok(false)
}

/// Forgets the token of `server`: whether there was one.
///
/// # Errors
/// When the file cannot be read or written.
pub fn forget(server: &str) -> std::io::Result<bool> {
    let mut tokens = load()?;
    let removed = tokens.remove(server).is_some();
    if removed {
        store(&tokens)?;
    }
    Ok(removed)
}

fn shown() -> String {
    path().map_or_else(|| FILE.to_string(), |file| file.display().to_string())
}

/// The write failure of the credentials file as an error.
pub fn write_error(error: &std::io::Error) -> CliError {
    refused("WRITE_DENIED", format!("cannot write {}: {error}", shown()))
}
