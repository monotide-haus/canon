//! Uploaded files: `PUT /repos/<owner>/<name>/uploads/<sha256>` keeps the bytes under the data folder, by repository,
//! until a day after they were last sent or used. A call about works takes its files away ([`Uploads::take`]), for they may be of a
//! private work: they go when the call ends, however it ends.

use std::fs::File;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use canon_model::server::{MIB, UPLOAD_MAX_MIB};
use ring::digest::{Context, SHA256};

use crate::errors::error;
use crate::run::{Repository, log_problem};

/// How long an upload nothing uses is kept.
pub const KEEP: Duration = Duration::from_hours(24);

/// How the name of the folder of a [`Taken`] begins.
const TAKEN: &str = ".taken-";

/// The files one call took: nobody else finds them, and they are removed when this is dropped.
#[derive(Debug)]
pub struct Taken {
    folder: PathBuf,
}

impl Drop for Taken {
    fn drop(&mut self) {
        match std::fs::remove_dir_all(&self.folder) {
            Err(problem) if problem.kind() != std::io::ErrorKind::NotFound => {
                log_problem("the files of a call cannot be removed", &problem);
            }
            _ => {}
        }
    }
}

/// The uploads of every repository.
#[derive(Debug)]
pub struct Uploads {
    directory: PathBuf,
    /// The most bytes one of them may hold.
    limit: u64,
    /// Numbers the part files of this process.
    next: AtomicU64,
}

/// Whether `text` is a SHA-256 as the path of an upload writes it.
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn too_large(limit: u64) -> atip::Error {
    error(
        "INPUT_TOO_LARGE",
        format!("an upload is at most {limit} bytes"),
    )
    .reason("TOO_MANY_BYTES")
    .field("")
}

fn failed(problem: &std::io::Error) -> atip::Error {
    log_problem("an upload cannot be kept", problem);
    error(
        "UPSTREAM_UNAVAILABLE",
        "the server cannot keep the upload now",
    )
}

impl Uploads {
    /// The uploads under `data`.
    pub fn new(data: &Path) -> Uploads {
        Uploads {
            directory: data.join("uploads"),
            limit: UPLOAD_MAX_MIB * MIB,
            next: AtomicU64::new(0),
        }
    }

    /// The same, each of at most `mib` MiB.
    #[must_use]
    pub fn of_at_most(mut self, mib: u64) -> Uploads {
        self.limit = mib.saturating_mul(MIB);
        self
    }

    /// The most bytes one upload may hold.
    pub fn limit(&self) -> u64 {
        self.limit
    }

    fn folder(&self, repository: &Repository) -> PathBuf {
        self.directory
            .join(repository.owner())
            .join(repository.name())
    }

    /// The upload `sha256` of `repository`; being asked for counts as a use.
    pub fn find(&self, repository: &Repository, sha256: &str) -> Option<PathBuf> {
        if !is_sha256(sha256) {
            return None;
        }
        let path = self.folder(repository).join(sha256);
        let held = File::options().write(true).open(&path).ok()?;
        // an upload whose time cannot be set is still there, only swept sooner
        let _ = held.set_modified(SystemTime::now());
        Some(path)
    }

    /// Room for the files one call about `repository` takes.
    pub fn taken(&self, repository: &Repository) -> Taken {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        Taken {
            folder: self
                .folder(repository)
                .join(format!("{TAKEN}{}-{number}", std::process::id())),
        }
    }

    /// The upload `sha256` of `repository`, moved into `taken`. Its name stays the hash. Another call that wants the same bytes
    /// is told to send them again.
    pub fn take(&self, repository: &Repository, sha256: &str, taken: &Taken) -> Option<PathBuf> {
        if !is_sha256(sha256) {
            return None;
        }
        let place = taken.folder.join(sha256);
        if place.is_file() {
            return Some(place);
        }
        std::fs::create_dir_all(&taken.folder).ok()?;
        std::fs::rename(self.folder(repository).join(sha256), &place).ok()?;
        Some(place)
    }

    /// Removes what the calls of a server that was killed had taken. For a server that takes no calls yet.
    pub fn clear_taken(&self) {
        self.each(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with(TAKEN) {
                drop(Taken {
                    folder: path.to_path_buf(),
                });
            }
        });
    }

    /// Keeps what `body` holds as the upload `sha256`; `true` when it was not held before.
    ///
    /// # Errors
    /// `INPUT_TOO_LARGE` past [`Uploads::limit`], `INPUT_INVALID` when the bytes have another hash.
    pub fn put(
        &self,
        repository: &Repository,
        sha256: &str,
        body: &mut dyn Read,
    ) -> Result<bool, atip::Error> {
        if !is_sha256(sha256) {
            return Err(
                error("INPUT_INVALID", "the path names a SHA-256 in lowercase hex")
                    .reason("INVALID_VALUE")
                    .field("/sha256"),
            );
        }
        let folder = self.folder(repository);
        std::fs::create_dir_all(&folder).map_err(|e| failed(&e))?;
        let part = folder.join(format!(
            ".part-{}-{}",
            std::process::id(),
            self.next.fetch_add(1, Ordering::Relaxed)
        ));
        let kept = receive(&part, sha256, body, self.limit).and_then(|()| {
            let path = folder.join(sha256);
            let new = !path.exists();
            std::fs::rename(&part, path).map_err(|e| failed(&e))?;
            Ok(new)
        });
        if kept.is_err() {
            // the sweep takes what cannot be removed now
            let _ = std::fs::remove_file(&part);
        }
        kept
    }

    /// Removes every upload last sent or used before `now` minus [`KEEP`].
    pub fn sweep(&self, now: SystemTime) {
        self.each(|upload| {
            let old = upload
                .metadata()
                .and_then(|held| held.modified())
                .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age >= KEEP));
            // the folder of a call goes with the call
            if old
                && !upload.is_dir()
                && let Err(problem) = std::fs::remove_file(upload)
            {
                log_problem("an old upload cannot be removed", &problem);
            }
        });
    }

    /// Runs `with` for everything that lies in the folder of a repository.
    fn each(&self, with: impl Fn(&Path)) {
        let entries = |folder: &Path| {
            std::fs::read_dir(folder)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .map(|entry| entry.path())
        };
        for owner in entries(&self.directory) {
            for repository in entries(&owner) {
                for held in entries(&repository) {
                    with(&held);
                }
            }
        }
    }
}

/// Writes `body` to `part` and checks its size and hash.
fn receive(part: &Path, sha256: &str, body: &mut dyn Read, limit: u64) -> Result<(), atip::Error> {
    let mut file = File::create(part).map_err(|e| failed(&e))?;
    let mut hash = Context::new(&SHA256);
    let mut chunk = vec![0; 64 * 1024];
    let mut size = 0u64;
    loop {
        let read = body.read(&mut chunk).map_err(|problem| {
            log_problem("an upload was cut off", &problem);
            error("INPUT_INVALID", "the body did not arrive whole")
                .reason("SYNTAX")
                .field("")
        })?;
        if read == 0 {
            break;
        }
        size = size.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
        if size > limit {
            return Err(too_large(limit));
        }
        hash.update(&chunk[..read]);
        file.write_all(&chunk[..read]).map_err(|e| failed(&e))?;
    }
    file.flush().map_err(|e| failed(&e))?;
    if hex(hash.finish().as_ref()) != sha256 {
        return Err(error("INPUT_INVALID", "the bytes have another SHA-256")
            .reason("INVALID_VALUE")
            .field("/sha256"));
    }
    Ok(())
}
