//! The line in which runs of canon wait: no more at once than the machine carries, and first come, first served.
//!
//! A run over a large repository is seconds of one CPU and some hundred megabytes. Ten at once on one CPU each take ten times
//! as long, so all of them reach their time limit and none is answered; one after the other, each is answered.
//!
//! A run takes its place inside the repository's lock. Who has a place waits for nothing more, so places always come free.

use std::collections::VecDeque;
use std::fs;
use std::num::NonZeroUsize;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::available_parallelism;
use std::time::{Duration, Instant};

/// How long a run waits for its place. With the 60 seconds of the run itself this is the two minutes a proxy in front waits.
const PATIENCE: Duration = Duration::from_secs(60);
/// What one run may hold: 165 MiB were measured with 26,000 records.
const RUN_MEMORY: u64 = 256 * 1024 * 1024;
/// The memory limit of the container the server runs in; `max` without one.
const MEMORY_LIMIT: &str = "/sys/fs/cgroup/memory.max";

/// The line.
#[derive(Debug)]
pub struct Line {
    places: usize,
    patience: Duration,
    state: Mutex<State>,
    moved: Condvar,
}

#[derive(Debug, Default)]
struct State {
    running: usize,
    next: u64,
    waiting: VecDeque<u64>,
}

/// A place, given back when it is dropped.
#[derive(Debug)]
pub struct Place<'a>(&'a Line);

impl Line {
    /// A line with `places` for runs at the same time, in which nobody waits longer than `patience`.
    pub fn new(places: NonZeroUsize, patience: Duration) -> Line {
        Line {
            places: places.get(),
            patience,
            state: Mutex::default(),
            moved: Condvar::new(),
        }
    }

    /// As many places as this machine or container has CPUs, and fewer where its memory does not hold that many runs.
    pub fn of_this_machine() -> Line {
        let limit = fs::read_to_string(MEMORY_LIMIT)
            .ok()
            .and_then(|text| text.trim().parse().ok());
        let processors = available_parallelism().unwrap_or(NonZeroUsize::MIN);
        Line::new(places(processors, limit), PATIENCE)
    }

    /// Waits for a place.
    ///
    /// # Errors
    /// The time it waited, when no place came free in that time.
    pub fn enter(&self) -> Result<Place<'_>, Duration> {
        let deadline = Instant::now() + self.patience;
        let mut state = self.state();
        let ticket = state.next;
        state.next += 1;
        state.waiting.push_back(ticket);
        loop {
            if state.running < self.places && state.waiting.front() == Some(&ticket) {
                state.waiting.pop_front();
                state.running += 1;
                break;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                state.waiting.retain(|held| *held != ticket);
                drop(state);
                self.moved.notify_all();
                return Err(self.patience);
            }
            state = self
                .moved
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        drop(state);
        // the next one is the first now, and there may be a place for it too
        self.moved.notify_all();
        Ok(Place(self))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.state().running -= 1;
        self.0.moved.notify_all();
    }
}

/// The places for `processors` CPUs and a memory limit of `limit` bytes. The server and git keep the share of one run.
fn places(processors: NonZeroUsize, limit: Option<u64>) -> NonZeroUsize {
    let held = limit
        .and_then(|bytes| usize::try_from((bytes / RUN_MEMORY).saturating_sub(1)).ok())
        .map_or(processors, |runs| {
            NonZeroUsize::new(runs).unwrap_or(NonZeroUsize::MIN)
        });
    processors.min(held)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(number: usize) -> NonZeroUsize {
        NonZeroUsize::new(number).unwrap()
    }

    #[test]
    fn the_places_follow_the_cpus_and_the_memory() {
        let gib = |number: u64| Some(number * 1024 * 1024 * 1024);
        assert_eq!(places(count(1), gib(2)), count(1));
        assert_eq!(places(count(4), gib(4)), count(4));
        // a pod with a memory limit and no CPU limit sees every CPU of its node
        assert_eq!(places(count(32), gib(2)), count(7));
        assert_eq!(places(count(8), Some(1)), count(1));
        assert_eq!(places(count(8), None), count(8));
    }

    #[test]
    fn who_gives_up_leaves_the_line_and_the_next_one_gets_the_place() {
        let line = Line::new(count(1), Duration::from_millis(50));
        let place = line.enter().unwrap();
        assert_eq!(line.enter().err(), Some(Duration::from_millis(50)));
        drop(place);
        assert!(line.enter().is_ok());
    }
}
