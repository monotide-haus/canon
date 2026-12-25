//! The works not everyone may read.
//!
//! The records of the repository hold a stand-in for each event of a private work: its id, its place, its time and the state it
//! left the work in, with `private` as the actor. The event itself lies in the folder the server keeps for it, under its id, and
//! is there before the stand-in is. One whose stand-in never came is read by nobody.

use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use canon_model::work_event::WorkState;
use canon_model::{Actor, WorkContent, WorkEvent, WorkEventId};

use super::event::Work;

/// The actor of every stand-in.
const NOBODY: &str = "private";

fn file_of(folder: &Path, id: WorkEventId) -> PathBuf {
    folder.join(format!("{id}.json"))
}

/// The state the work is in after `event`, which found it in `before`.
fn after(event: &WorkEvent, before: WorkState) -> WorkState {
    match &event.content {
        WorkContent::Close(_) if before == WorkState::Open => WorkState::Closed,
        WorkContent::Withdraw { .. } if before == WorkState::Open => WorkState::Withdrawn,
        WorkContent::Private { state } => *state,
        _ => before,
    }
}

/// What the records say of `events`, which found their work in the state `before`.
pub(crate) fn stand_ins(events: &[WorkEvent], before: WorkState) -> Vec<WorkEvent> {
    let mut state = before;
    events
        .iter()
        .map(|event| {
            state = after(event, state);
            let mut envelope = event.envelope.clone();
            envelope.actor = Actor::new_unattributed(NOBODY);
            WorkEvent {
                envelope,
                event_id: event.event_id,
                work_id: event.work_id.clone(),
                seq: event.seq,
                hold: None,
                content: WorkContent::Private { state },
            }
        })
        .collect()
}

/// The work as somebody sees it who may not read it.
pub(crate) fn hidden(work: &Work) -> Work {
    Work {
        events: stand_ins(&work.events, WorkState::Open),
    }
}

/// Keeps `events` in `folder`, for its owner alone, and returns when they are on the disk.
pub(crate) fn keep(folder: &Path, events: &[WorkEvent]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for event in events {
        let to = file_of(folder, event.event_id);
        let part = to.with_extension(format!("part-{}", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&part)?;
        let event = serde_json::to_vec(event)?;
        file.write_all(&event)?;
        file.sync_all()?;
        std::fs::rename(&part, &to)?;
    }
    // the names too: without it a file may be gone after a crash
    #[cfg(unix)]
    File::open(folder)?.sync_all()?;
    Ok(())
}

/// The event `stand_in` stands for; what is wrong when it does not read.
pub(crate) fn read(folder: &Path, stand_in: &WorkEvent) -> Result<WorkEvent, String> {
    let bytes = std::fs::read(file_of(folder, stand_in.event_id))
        .map_err(|error| format!("the event of a private work cannot be read: {error}"))?;
    let event: WorkEvent = serde_json::from_slice(&bytes)
        .map_err(|error| format!("the event of a private work does not read: {error}"))?;
    if event.event_id != stand_in.event_id || event.work_id != stand_in.work_id {
        return Err("the event of a private work is another one than the records name".to_string());
    }
    Ok(event)
}
