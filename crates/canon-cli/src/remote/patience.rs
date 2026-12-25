//! How long a call about a hold waits for a canon server that is away for a moment: one that starts anew, moves a repository
//! in, waits for its git host or migrates its records. An opening and a draft do not wait: [`super::kept`] has them.

use std::time::{Duration, Instant};

use super::client;
use crate::cli_error::CliError;

/// The operations that wait. What they say is worth nothing to the caller until the server has it.
pub(crate) const WAITING: [&str; 5] = [
    "works.ask",
    "works.claim",
    "works.close",
    "works.hand",
    "works.take-over",
];
/// The argument with which a call does not wait. The server is not sent it.
pub(crate) const NO_WAIT: &str = "noWait";

const PATIENCE: Duration = Duration::from_mins(5);
/// The seconds between two tries; the last one repeats.
const PAUSES: [u64; 5] = [1, 2, 3, 5, 10];

/// The errors of a server that is there again in a moment. A bug of the server and a run that took too long are not among
/// them: they come again.
const PASSING: [&str; 4] = [
    "REMOTE_UNAVAILABLE",
    "UPSTREAM_UNAVAILABLE",
    "WRITE_CONFIRMATION_TIMEOUT",
    "WRITE_UNAVAILABLE",
];

pub(crate) fn is_passing(error: &CliError) -> bool {
    PASSING.contains(&error.code())
}

/// [`PATIENCE`], or the milliseconds of `CANON_TEST_SERVER_PATIENCE_MS` in a debug build (the tests' way to its end).
fn longest() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(millis) = std::env::var("CANON_TEST_SERVER_PATIENCE_MS")
        .ok()
        .and_then(|text| text.parse::<u64>().ok())
    {
        return Duration::from_millis(millis);
    }
    PATIENCE
}

/// The wait of one call.
pub(crate) struct Patience {
    /// When the first try failed: however long that one took, there is a second.
    since: Option<Instant>,
    longest: Duration,
    tries: usize,
}

impl Patience {
    /// The wait of `call`; `None` when it does not wait.
    pub(crate) fn of(call: &client::Sending<'_>) -> Option<Patience> {
        (WAITING.contains(&call.operation) && !call.is_hasty).then(|| Patience {
            since: None,
            longest: longest(),
            tries: 0,
        })
    }

    /// Waits before the next try, and says once why. `false` when the time is over.
    pub(crate) fn wait(&mut self, why: &str) -> bool {
        let since = *self.since.get_or_insert_with(Instant::now);
        let left = self.longest.saturating_sub(since.elapsed());
        if left.is_zero() {
            return false;
        }
        if self.tries == 0 {
            eprintln!(
                "{why}. canon tries again for {}; to fail at once, say --no-wait",
                said(left)
            );
        }
        let pause = Duration::from_secs(PAUSES[self.tries.min(PAUSES.len() - 1)]);
        self.tries += 1;
        // the last try is made when the time is over
        std::thread::sleep(pause.min(left));
        true
    }

    /// How long it was waited, for the error a call ends with; `None` when it was not.
    pub(crate) fn waited(&self) -> Option<String> {
        self.since.map(|since| said(since.elapsed()))
    }
}

fn said(time: Duration) -> String {
    let seconds = time.as_secs_f64().round();
    if seconds < 60.0 {
        format!("{seconds} s")
    } else {
        format!("{} min", (seconds / 60.0).round())
    }
}
