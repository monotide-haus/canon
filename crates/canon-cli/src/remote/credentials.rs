//! What canon shows a canon server to be let in: the token it keeps for the server in `canon/credentials.json` in the
//! user's configuration directory (`XDG_CONFIG_HOME`, else `~/.config`), mode 0600, one token per server URL; or, when
//! `CANON_TOKEN_FILE` names a file, the identity token the machine's platform writes there, and nothing else.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use canon_model::server::is_private_address;
use serde_json::Value;

use crate::cli_error::{refused, CliError};

/// The variable that names the file of the machine's identity token.
pub const TOKEN_FILE_ENV: &str = "CANON_TOKEN_FILE";

/// What the calls to one server are sent with.
#[derive(Debug)]
pub enum Credential {
    /// The token kept for the server, `None` for none.
    Kept(Option<String>),
    /// The file [`TOKEN_FILE_ENV`] names, read for each request: the platform writes a new token into it in time.
    File(PathBuf),
}

impl Credential {
    /// What `server` is sent. A variable that is set stands for the file alone: the kept tokens are not looked at.
    ///
    /// # Errors
    /// `REMOTE_CREDENTIALS_INVALID` for a credentials file that does not read.
    pub fn of(server: &str) -> Result<Credential, CliError> {
        Ok(
            match std::env::var_os(TOKEN_FILE_ENV).filter(|value| !value.is_empty()) {
                Some(file) => Credential::File(file.into()),
                None => Credential::Kept(load()?.remove(server)),
            },
        )
    }

    /// The token of one request to `server`.
    ///
    /// # Errors
    /// `REMOTE_CREDENTIALS_INVALID` when the file holds no identity token for `server`.
    pub fn token(&self, server: &str) -> Result<Option<Cow<'_, str>>, CliError> {
        match self {
            Credential::Kept(token) => Ok(token.as_deref().map(Cow::Borrowed)),
            Credential::File(file) => identity_token(file, server).map(|token| Some(token.into())),
        }
    }
}

/// The token in `file`, which is sent to `server` only when it was made for it: a checked-out `canon.yaml` may name any
/// server. No refusal repeats a part of the file.
fn identity_token(file: &Path, server: &str) -> Result<String, CliError> {
    let refuse = |why: String| {
        Err(refused(
            "REMOTE_CREDENTIALS_INVALID",
            format!("{TOKEN_FILE_ENV}: {why}; nothing was sent"),
        ))
    };
    let shown = file.display();
    if !file.is_absolute() {
        return refuse(format!("{shown} is not an absolute path"));
    }
    if !is_private_address(server) {
        return refuse(format!(
            "{server} is not https, so the token of {shown} is not sent there"
        ));
    }
    let text = match read_bounded(file) {
        Ok(text) => text,
        Err(why) => return refuse(format!("cannot read {shown}: {why}")),
    };
    let token = text.trim();
    if !is_for(token, server) {
        return refuse(format!(
            "{shown} holds no identity token whose audience is {server}"
        ));
    }
    Ok(token.to_string())
}

/// The most a token file may hold: a platform's token is a few kilobytes.
const TOKEN_FILE_BYTES: u64 = 64 * 1024;

/// The text of `file`, a regular file or a link to one, of at most [`TOKEN_FILE_BYTES`].
fn read_bounded(file: &Path) -> Result<String, String> {
    // asked before it is opened: opening a FIFO waits for someone to write
    if !std::fs::metadata(file)
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("it is not a regular file".to_string());
    }
    let mut text = String::new();
    std::fs::File::open(file)
        .and_then(|open| open.take(TOKEN_FILE_BYTES + 1).read_to_string(&mut text))
        .map_err(|error| error.to_string())?;
    if text.len() as u64 > TOKEN_FILE_BYTES {
        return Err("it is larger than 64 KiB".to_string());
    }
    Ok(text)
}

/// Whether `token` is a JWT of three parts whose `aud` names `server`. Its signature is the server's to check.
fn is_for(token: &str, server: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    let [_, claims, _] = parts[..] else {
        return false;
    };
    if !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return false;
    }
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(claims.trim_end_matches('='))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|claims| match &claims["aud"] {
            Value::String(audience) => audience == server,
            Value::Array(list) => list
                .iter()
                .any(|audience| audience.as_str() == Some(server)),
            _ => false,
        })
}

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
///
/// # Errors
/// `REMOTE_CREDENTIALS_INVALID`.
fn load() -> Result<BTreeMap<String, String>, CliError> {
    let Some(file) = path() else {
        return Ok(BTreeMap::new());
    };
    let unreadable = |why: &str| {
        refused(
            "REMOTE_CREDENTIALS_INVALID",
            format!("cannot read {}: {why}", file.display()),
        )
    };
    match std::fs::read_to_string(&file) {
        // the parser's message can repeat a piece of the file
        Ok(text) => serde_json::from_str(&text)
            .map_err(|_hidden| unreadable("it is not a credentials file canon wrote")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(unreadable(&error.to_string())),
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

/// Keeps `token` for `server`, replacing what was kept; whether it was kept already.
///
/// # Errors
/// `REMOTE_CREDENTIALS_INVALID` for a file that does not read, `WRITE_DENIED` when it cannot be written.
pub fn keep(server: &str, token: &str) -> Result<bool, CliError> {
    let mut tokens = load()?;
    if tokens.get(server).is_some_and(|kept| kept == token) {
        return Ok(true);
    }
    tokens.insert(server.to_string(), token.to_string());
    store(&tokens).map_err(|error| write_error(&error))?;
    Ok(false)
}

/// Forgets the token of `server`: whether there was one.
///
/// # Errors
/// `REMOTE_CREDENTIALS_INVALID` for a file that does not read, `WRITE_DENIED` when it cannot be written.
pub fn forget(server: &str) -> Result<bool, CliError> {
    let mut tokens = load()?;
    let removed = tokens.remove(server).is_some();
    if removed {
        store(&tokens).map_err(|error| write_error(&error))?;
    }
    Ok(removed)
}

fn shown() -> String {
    path().map_or_else(|| FILE.to_string(), |file| file.display().to_string())
}

/// The write failure of the credentials file as an error.
fn write_error(error: &std::io::Error) -> CliError {
    refused("WRITE_DENIED", format!("cannot write {}: {error}", shown()))
}
