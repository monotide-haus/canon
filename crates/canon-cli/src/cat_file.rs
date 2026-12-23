//! One `git cat-file --batch` process for the many objects a command reads.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use canon_store::git::GitCall;

/// One `git cat-file --batch` process: a request line in, a header and
/// the object's bytes out.
#[derive(Debug)]
pub(crate) struct CatFile {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl CatFile {
    pub(crate) fn spawn(repo: &Path) -> std::io::Result<Self> {
        let mut child = GitCall::new(repo)
            .args(["cat-file", "--batch"])
            .no_lazy_fetch()
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::other("the child has no pipes"));
        };
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    /// The object `spec` names, as `(type, bytes)`; `None` when git has
    /// no such object here.
    pub(crate) fn read(&mut self, spec: &str) -> std::io::Result<Option<(String, Vec<u8>)>> {
        if spec.contains(['\n', '\r']) {
            return Ok(None);
        }
        // A request to a child that is gone would end canon with SIGPIPE.
        if self.child.try_wait()?.is_some() {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        writeln!(self.stdin, "{spec}")?;
        self.stdin.flush()?;
        let mut header = String::new();
        if self.stdout.read_line(&mut header)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let fields: Vec<&str> = header.split_whitespace().collect();
        let [_, kind, size] = fields.as_slice() else {
            return Ok(None);
        };
        let Ok(size) = size.parse::<usize>() else {
            return Ok(None);
        };
        let mut bytes = vec![0; size + 1];
        self.stdout.read_exact(&mut bytes)?;
        bytes.truncate(size);
        Ok(Some((kind.to_string(), bytes)))
    }
}

impl Drop for CatFile {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
