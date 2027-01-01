//! A run of the canon binary as a child process: its command, its environment and its end.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::catalog;

fn read_pipe(
    mut pipe: impl Read + Send + 'static,
    at: usize,
    done: mpsc::Sender<(usize, std::io::Result<Vec<u8>>)>,
) {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = pipe.read_to_end(&mut bytes).map(|_| bytes);
        // the receiver is gone once the run was given up
        let _ = done.send((at, read));
    });
}

/// The stdout, stderr and status of a run that ended.
type Ended = (Vec<u8>, Vec<u8>, ExitStatus);

/// What `child` printed and its status; `None` when it did not end before `deadline`. A child that did not end, or
/// whose output cannot be read, is killed.
pub(crate) fn finish(child: &mut Child, deadline: Instant) -> std::io::Result<Option<Ended>> {
    let finished = collect(child, deadline);
    if !matches!(finished, Ok(Some(_))) {
        // it may have ended meanwhile: then there is nothing to stop
        let _ = child.kill();
        let _ = child.wait();
    }
    finished
}

fn collect(child: &mut Child, deadline: Instant) -> std::io::Result<Option<Ended>> {
    let (done, ended) = mpsc::channel();
    let mut printed = [Vec::new(), Vec::new()];
    if let Some(pipe) = child.stdout.take() {
        read_pipe(pipe, 0, done.clone());
    }
    if let Some(pipe) = child.stderr.take() {
        read_pipe(pipe, 1, done.clone());
    }
    drop(done);
    loop {
        match ended.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok((at, bytes)) => printed[at] = bytes?,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => return Ok(None),
        }
    }
    // both pipes are closed: the process is ending
    loop {
        if let Some(status) = child.try_wait()? {
            let [stdout, stderr] = printed;
            return Ok(Some((stdout, stderr, status)));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What a run of canon takes from the server's own environment.
pub(crate) fn own_environment() -> Vec<(&'static str, OsString)> {
    [
        "PATH",
        "HOME",
        "TMPDIR",
        "CANON_APPROVAL_VERIFIER",
        "CANON_APPROVAL_VERIFIER_HEADERS",
        "CANON_APPROVAL_VERIFIER_TOKEN_HEADER",
        "CANON_APPROVAL_VERIFIER_TOKEN_FILE",
        "CANON_DIRECTIVE_VERIFIER",
        "CANON_DIRECTIVE_VERIFIER_HEADERS",
        "CANON_DIRECTIVE_VERIFIER_TOKEN_HEADER",
        "CANON_DIRECTIVE_VERIFIER_TOKEN_FILE",
    ]
    .into_iter()
    .filter_map(|name| std::env::var_os(name).map(|value| (name, value)))
    .collect()
}

/// The canon binary at `canon` with `environment` and nothing else of the server's own. Its output is piped.
pub(crate) fn canon_command(canon: &Path, environment: &[(&str, OsString)]) -> Command {
    let mut command = Command::new(canon);
    command
        .env_clear()
        .envs(environment.iter().map(|(name, value)| (name, value)))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Checks that the canon binary at `canon` offers the operations this server was built with: a call of one it lacks
/// would fail with an answer that says nothing of the cause. The number of them.
///
/// # Errors
/// The binary does not run or does not answer within `timeout`, gives no operation list, or another list than the
/// server's.
pub fn check_canon(canon: &Path, timeout: Duration) -> Result<usize, String> {
    let path = canon.display();
    let mut child = canon_command(canon, &own_environment())
        .args(["schema", "--json"])
        .stdin(Stdio::null())
        .spawn()
        .map_err(|problem| format!("the canon binary {path} cannot be run: {problem}"))?;
    let (stdout, _, status) = finish(&mut child, Instant::now() + timeout)
        .map_err(|problem| format!("the canon binary {path} cannot be read: {problem}"))?
        .ok_or_else(|| format!("the canon binary {path} did not answer `schema --json` in time"))?;
    let answer = serde_json::from_slice::<Value>(&stdout)
        .ok()
        .filter(|_| status.success())
        .ok_or_else(|| format!("the canon binary {path} gives no operation list ({status})"))?;
    let listed = catalog::listed_tree();
    let ours = catalog::operation_ids(&listed);
    let theirs = catalog::operation_ids(&answer["data"]);
    if ours == theirs {
        return Ok(ours.len());
    }
    let alone = |whose: &str, held: &BTreeSet<&str>, other: &BTreeSet<&str>| {
        let names: Vec<&str> = held.difference(other).copied().take(5).collect();
        (!names.is_empty()).then(|| format!("only {whose} has {}", names.join(", ")))
    };
    let differences: Vec<String> = [
        alone("the server", &ours, &theirs),
        alone("the binary", &theirs, &ours),
    ]
    .into_iter()
    .flatten()
    .collect();
    Err(format!(
        "the canon binary {path} ({}) and this server ({}) do not have the same operations: {}; install both from one release",
        answer["meta"]["toolVersion"]
            .as_str()
            .unwrap_or("version unknown"),
        crate::VERSION,
        differences.join("; ")
    ))
}
