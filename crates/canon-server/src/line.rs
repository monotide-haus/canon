//! The line in which runs of canon wait: no more at once than the machine carries, and first come, first served.
//!
//! A run over a large repository is seconds of one CPU and some hundred megabytes. Ten at once on one CPU each take ten times
//! as long, so all of them reach their time limit and none is answered; one after the other, each is answered.
//!
//! Everywhere in the same order: the commit is fetched, then the repository's lock is taken, then a place in this line. Who has
//! a place waits for nothing more, so places always come free. The wait for the lock counts neither against the wait in line nor
//! against the time of the run: writes to one repository follow each other, each with its whole time.

use std::collections::VecDeque;
use std::fs;
use std::num::NonZeroUsize;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::available_parallelism;
use std::time::{Duration, Instant};

/// How long a run waits for its place. With the 60 seconds of the run itself this is the two minutes a proxy in front waits.
const PATIENCE: Duration = Duration::from_secs(60);
/// The least a run is counted with, and the share of the server and git.
const SHARE: u64 = 256 * 1024 * 1024;
/// What a run holds in a repository without records, and for each record. Measured: 25 MiB with 760 records, 81 MiB
/// with 11,000, 165 MiB with 28,700, 467 MiB with 79,000; counted with four tenths as much again or more. The events of works
/// count too: `status` and the gate hold them, 270 MiB with 26,250 of them and 48 MiB without.
const RUN_BASE: u64 = 64 * 1024 * 1024;
const RUN_PER_RECORD: u64 = 8 * 1024;
/// The memory limit of the container the server runs in; `max` without one.
const MEMORY_LIMIT: &str = "/sys/fs/cgroup/memory.max";

/// The line.
#[derive(Debug)]
pub struct Line {
    places: usize,
    /// The bytes all runs together may hold; one run alone always starts.
    memory: u64,
    patience: Duration,
    state: Mutex<State>,
    moved: Condvar,
}

#[derive(Debug, Default)]
struct State {
    running: usize,
    held: u64,
    next: u64,
    waiting: VecDeque<u64>,
}

/// A place, given back when it is dropped.
#[derive(Debug)]
pub struct Place<'a> {
    line: &'a Line,
    memory: u64,
}

impl Line {
    /// A line with `places` for runs at the same time that together hold `memory` bytes, in which nobody waits longer than
    /// `patience`.
    pub fn new(places: NonZeroUsize, memory: u64, patience: Duration) -> Line {
        Line {
            places: places.get(),
            memory,
            patience,
            state: Mutex::default(),
            moved: Condvar::new(),
        }
    }

    /// As many places as this machine or container has CPUs, and the memory its limit leaves beside the server's share.
    pub fn of_this_machine() -> Line {
        let limit = fs::read_to_string(MEMORY_LIMIT)
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok());
        let processors = available_parallelism().unwrap_or(NonZeroUsize::MIN);
        let memory = limit.map_or(u64::MAX, |bytes| bytes.saturating_sub(SHARE));
        Line::new(processors, memory, PATIENCE)
    }

    /// Waits for a place for a run in a repository with `records` records; without a number it runs alone. What the call has
    /// waited for since `since` counts as waiting too.
    ///
    /// # Errors
    /// The time it waited, when no place came free in that time.
    pub fn enter(&self, records: Option<u64>, since: Instant) -> Result<Place<'_>, Duration> {
        let deadline = since + self.patience;
        let memory = records.map_or(u64::MAX, run_memory);
        let mut state = self.state();
        let ticket = state.next;
        state.next += 1;
        state.waiting.push_back(ticket);
        loop {
            let fits = state.running == 0
                || (state.running < self.places
                    && state.held.saturating_add(memory) <= self.memory);
            if fits && state.waiting.front() == Some(&ticket) {
                state.waiting.pop_front();
                state.running += 1;
                state.held = state.held.saturating_add(memory);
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
        Ok(Place { line: self, memory })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut state = self.line.state();
        state.running -= 1;
        state.held = state.held.saturating_sub(self.memory);
        drop(state);
        self.line.moved.notify_all();
    }
}

/// What a run is counted with in a repository with `records` records.
fn run_memory(records: u64) -> u64 {
    RUN_BASE
        .saturating_add(records.saturating_mul(RUN_PER_RECORD))
        .max(SHARE)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn line(places: usize, limit: u64) -> Line {
        let places = NonZeroUsize::new(places).unwrap();
        Line::new(places, limit - SHARE, Duration::from_millis(50))
    }

    /// How many runs start at once, each in a repository with `records` records.
    fn at_once(line: &Line, records: u64) -> usize {
        std::iter::from_fn(|| line.enter(Some(records), Instant::now()).ok())
            .collect::<Vec<_>>()
            .len()
    }

    #[test]
    fn the_runs_at_once_follow_the_cpus_and_the_memory_their_repositories_need() {
        assert_eq!(at_once(&line(1, 2 * GIB), 26_000), 1);
        assert_eq!(at_once(&line(4, 4 * GIB), 26_000), 4);
        // a pod with a memory limit and no CPU limit sees every CPU of its node
        assert_eq!(at_once(&line(32, 2 * GIB), 1_000), 7);
        assert_eq!(at_once(&line(32, 2 * GIB), 60_000), 3);
        // one run starts however much it needs
        assert_eq!(at_once(&line(8, GIB), 1_000_000), 1);
    }

    #[test]
    fn a_large_repository_leaves_less_for_the_next_one() {
        let line = line(8, 2 * GIB);
        let large = line.enter(Some(180_000), Instant::now()).unwrap();
        assert_eq!(at_once(&line, 1_000), 1);
        drop(large);
        assert_eq!(at_once(&line, 1_000), 7);
    }

    #[test]
    fn who_gives_up_leaves_the_line_and_the_next_one_gets_the_place() {
        let line = line(1, 2 * GIB);
        let place = line.enter(Some(1), Instant::now()).unwrap();
        assert_eq!(
            line.enter(Some(1), Instant::now()).err(),
            Some(Duration::from_millis(50))
        );
        drop(place);
        drop(line.enter(Some(1), Instant::now()).unwrap());
    }

    #[test]
    fn the_wait_before_the_line_counts_and_a_free_place_is_taken_all_the_same() {
        let line = Line::new(NonZeroUsize::MIN, u64::MAX, Duration::from_secs(60));
        let Some(before) = Instant::now().checked_sub(Duration::from_secs(60)) else {
            return;
        };
        let place = line.enter(Some(1), before).unwrap();
        let asked = Instant::now();
        line.enter(Some(1), before).unwrap_err();
        assert!(asked.elapsed() < Duration::from_secs(30), "it waited again");
        drop(place);
    }
}
