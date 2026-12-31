//! The one writer's turn of a repository, and the writes that share a push.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::{TOGETHER, TURN};
use crate::run::StoreError;
use crate::store::at;

/// How a push ended for every write in it.
#[derive(Debug, Clone)]
pub(crate) enum End {
    Done,
    Nothing(String),
    Unknown(String),
}

/// The writes whose commits lie aside for the next push.
#[derive(Debug)]
struct Batch {
    opened: Instant,
    writes: usize,
    end: Arc<OnceLock<End>>,
}

/// The writers of one repository. While a batch is open and nobody has the turn, a writer waits for it, who then pushes the
/// batch or leaves it to the next one.
#[derive(Debug, Default)]
pub(crate) struct Line {
    queue: Mutex<Queue>,
    moved: Condvar,
}

#[derive(Debug, Default)]
pub(crate) struct Queue {
    taken: bool,
    pub(crate) waiting: usize,
    batch: Option<Batch>,
    /// [`TURN`], held from a turn's begin until no batch is open.
    across: Option<File>,
}

/// The turn of one thread, over when this is dropped.
#[derive(Debug)]
pub(crate) struct Turn<'a>(&'a Line);

impl Line {
    pub(crate) fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn wait<'a>(
        &self,
        queue: MutexGuard<'a, Queue>,
        blocked: impl Fn(&Queue) -> bool,
    ) -> MutexGuard<'a, Queue> {
        self.moved
            .wait_while(queue, |queue| blocked(queue))
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The turn of a writer, who may join the open batch.
    pub(crate) fn writer(&self) -> Turn<'_> {
        let mut queue = self.queue();
        queue.waiting += 1;
        let mut queue = self.wait(queue, |queue| queue.taken);
        queue.waiting -= 1;
        queue.taken = true;
        Turn(self)
    }

    /// The turn of one who needs that no write is on its way.
    pub(crate) fn alone(&self) -> Turn<'_> {
        let queue = self.queue();
        let mut queue = self.wait(queue, |queue| queue.taken || queue.batch.is_some());
        queue.taken = true;
        Turn(self)
    }
}

impl Turn<'_> {
    /// Keep other processes out as well: `canon-server publish` runs beside the live server.
    pub(crate) fn across(&self, folder: &Path, limit: Duration) -> Result<(), StoreError> {
        if self.0.queue().across.is_some() {
            return Ok(());
        }
        let path = folder.join(TURN);
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path);
        let file = at("open", &path, file)?;
        let begun = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(TryLockError::Error(cause)) => return at("lock", &path, Err(cause)),
                Err(TryLockError::WouldBlock) if begun.elapsed() < limit => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(StoreError::Host(
                        "another canon-server process works with the git host".to_string(),
                    ));
                }
            }
        }
        self.0.queue().across = Some(file);
        Ok(())
    }

    pub(crate) fn is_first(&self) -> bool {
        self.0.queue().batch.is_none()
    }

    /// Count a write that made a commit, or judged on top of one: the end of the batch it is in, `None` when there is none.
    pub(crate) fn join(&self, made: bool) -> Option<Arc<OnceLock<End>>> {
        let mut queue = self.0.queue();
        if made {
            let batch = queue.batch.get_or_insert_with(|| Batch {
                opened: Instant::now(),
                writes: 0,
                end: Arc::default(),
            });
            batch.writes += 1;
        }
        queue.batch.as_ref().map(|batch| Arc::clone(&batch.end))
    }

    /// Whether the batch is to be pushed now, which takes writes for `gather`. When not, a writer waits who takes the next turn:
    /// only a turn ends its waiting.
    pub(crate) fn is_last(&self, gather: Duration) -> bool {
        let queue = self.0.queue();
        queue.waiting == 0
            || queue
                .batch
                .as_ref()
                .is_none_or(|batch| batch.writes >= TOGETHER || batch.opened.elapsed() >= gather)
    }

    pub(crate) fn close(&self, end: End) {
        if let Some(batch) = self.0.queue().batch.take() {
            // set once: the batch is taken with it
            drop(batch.end.set(end));
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // its commits still lie aside, and the next write settles them first
            self.close(End::Unknown("the server failed in the write".to_string()));
        }
        let mut queue = self.0.queue();
        queue.taken = false;
        if queue.batch.is_none() {
            queue.across = None;
        }
        drop(queue);
        self.0.moved.notify_all();
    }
}
