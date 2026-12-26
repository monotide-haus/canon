//! The one way the server runs `git` (it cannot use `canon_store::git`: the layers of `.agent-packs.yaml`).
//!
//! A call sees no `GIT_*` variable and no git configuration of the host, never prompts, ends within its deadline and answers
//! with stdout or a typed failure. Settings of one call travel in its environment (`GIT_CONFIG_*`), not on its command line.

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long a call on local objects may run.
pub const LOCAL: Duration = Duration::from_secs(120);

/// Why a git call gave no answer.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("cannot run {command}: {cause}")]
    Start {
        command: String,
        cause: std::io::Error,
    },
    #[error("`{command}` did not finish within {} s and was stopped", .limit.as_secs())]
    Stopped { command: String, limit: Duration },
    #[error("`{command}` failed: {said}")]
    Refused { command: String, said: String },
}

/// One git call in a directory.
#[derive(Debug)]
pub struct Git {
    command: Command,
    name: String,
    config: Vec<(String, String)>,
    stdin: Vec<u8>,
    limit: Duration,
}

impl Git {
    /// `git <args>` in `dir`; the first argument is the subcommand.
    pub fn new<I, S>(dir: &Path, args: I) -> Git
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Git::program("git", dir, args)
    }

    /// `git-lfs <args>` in `dir`, which runs under the same rules. Not `git lfs`: a deadline kills the process it started,
    /// and that is to be the one that moves the bytes.
    pub fn lfs<I, S>(dir: &Path, args: I) -> Git
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Git::program("git-lfs", dir, args)
    }

    fn program<I, S>(program: &'static str, dir: &Path, args: I) -> Git
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<OsString> = args
            .into_iter()
            .map(|arg| arg.as_ref().to_owned())
            .collect();
        let mut command = Command::new(program);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                command.env_remove(name);
            }
        }
        command
            .current_dir(dir)
            .env("LC_ALL", "C")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            // empty, so that no program of the host's `SSH_ASKPASS` is asked either
            .env("GIT_ASKPASS", "")
            .env("GIT_OPTIONAL_LOCKS", "0");
        let name = args
            .first()
            .map_or_default(|arg| arg.to_string_lossy().into_owned());
        command.args(args);
        Git {
            command,
            name: format!("{program} {name}"),
            config: Vec::new(),
            stdin: Vec::new(),
            limit: LOCAL,
        }
    }

    #[must_use]
    pub fn env(mut self, name: &str, value: impl AsRef<OsStr>) -> Git {
        self.command.env(name, value);
        self
    }

    /// The setting `key` for this call alone.
    #[must_use]
    pub fn config(mut self, key: impl Into<String>, value: impl Into<String>) -> Git {
        self.config.push((key.into(), value.into()));
        self
    }

    #[must_use]
    pub fn stdin(mut self, bytes: impl Into<Vec<u8>>) -> Git {
        self.stdin = bytes.into();
        self
    }

    #[must_use]
    pub fn limit(mut self, limit: Duration) -> Git {
        self.limit = limit;
        self
    }

    /// Run it: stdout when git exits 0.
    ///
    /// # Errors
    /// [`GitError`]: git did not start, did not end in time, or said no.
    pub fn run(mut self) -> Result<Vec<u8>, GitError> {
        self.command
            .env("GIT_CONFIG_COUNT", self.config.len().to_string());
        for (at, (key, value)) in self.config.iter().enumerate() {
            self.command
                .env(format!("GIT_CONFIG_KEY_{at}"), key)
                .env(format!("GIT_CONFIG_VALUE_{at}"), value);
        }
        let command = self.name.clone();
        let broken = |cause| GitError::Start {
            command: command.clone(),
            cause,
        };
        let mut child = self
            .command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(broken)?;
        if let Some(mut pipe) = child.stdin.take() {
            let bytes = std::mem::take(&mut self.stdin);
            // git may end without reading it all; its exit status says whether that is a failure
            std::thread::spawn(move || drop(pipe.write_all(&bytes)));
        }
        let stdout = collect(child.stdout.take());
        let stderr = collect(child.stderr.take());
        let stopped = |command: String, limit| GitError::Stopped { command, limit };
        let deadline = Instant::now() + self.limit;
        let Some(ended) = wait(&mut child, deadline).map_err(broken)? else {
            // only git itself is killed: its transport helper ends when the pipe between them closes
            child.kill().and_then(|()| child.wait()).map_err(broken)?;
            return Err(stopped(self.name, self.limit));
        };
        let left = || deadline.saturating_duration_since(Instant::now()) + Duration::from_secs(1);
        let (Ok(out), Ok(err)) = (stdout.recv_timeout(left()), stderr.recv_timeout(left())) else {
            return Err(stopped(self.name, self.limit));
        };
        if ended {
            Ok(out)
        } else {
            Err(GitError::Refused {
                command: self.name,
                said: String::from_utf8_lossy(&err).trim().to_string(),
            })
        }
    }

    /// [`Git::run`] as trimmed text.
    ///
    /// # Errors
    /// As [`Git::run`].
    pub fn text(self) -> Result<String, GitError> {
        self.run()
            .map(|out| String::from_utf8_lossy(&out).trim().to_string())
    }

    /// [`Git::text`], `None` when git ran and said no.
    ///
    /// # Errors
    /// When git did not run or did not end in time.
    pub fn answer(self) -> Result<Option<String>, GitError> {
        match self.text() {
            Ok(text) => Ok(Some(text)),
            Err(GitError::Refused { .. }) => Ok(None),
            Err(failure) => Err(failure),
        }
    }
}

/// Whether the child exited 0; `None` when `deadline` passed first.
fn wait(child: &mut Child, deadline: Instant) -> std::io::Result<Option<bool>> {
    let mut pause = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status.success()));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    }
}

/// Everything `pipe` holds, read on a thread of its own so that neither pipe of a child fills up.
fn collect(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            // what was read before a failure is still what git said
            drop(pipe.read_to_end(&mut bytes));
        }
        // nobody listens after a deadline
        drop(send.send(bytes));
    });
    receive
}
