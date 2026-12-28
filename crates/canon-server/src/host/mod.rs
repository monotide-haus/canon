//! The git host the records live on (`records:` in the settings). The host holds the truth and the folder is its copy:
//! [`RECORDS_REF`] never names a commit the host did not confirm.
//!
//! - **A write** runs alone in the folder; its commit is put aside as [`ASIDE`] and the folder goes back to the confirmed
//!   state. Only then it is pushed, so reads go on meanwhile. Confirmed, the folder is put on it.
//! - **The push** names the commit it expects on the host, so the host refuses it when it holds another one. It is never a
//!   push over somebody's commit.
//! - **A push without an answer** is settled by reading the host's branch. When the commit is not there it may still
//!   arrive, so the server first puts an empty commit in its place, which the late push then does not expect. When the host
//!   cannot be asked, the commit stays aside, over a restart too, and nothing more is written until it can.
//! - **The host wins** when it holds another state of the records. The server's own commits are kept as
//!   `refs/canon/replaced/<commit>`, a tag that says how many writes they are, until a person confirms it.
//!
//! - **Writers share a push.** Those that wait when a write has run go next, each on top of the one before, and the last of
//!   them pushes all the commits at once ([`Line`]). They have one outcome: none of them is put back without the others.
//!
//! - **A file in git LFS goes first.** The files of a commit are on the host before the commit is, so no record names a file
//!   the host does not have. A write whose files do not arrive is taken out alone.
//!
//! One writer's turn for each repository covers all of this. It is taken before the folder's lock and never by a read.

mod agree;
mod operator;
mod refs;
mod tend;
mod trouble;
mod turn;
mod write;

pub use operator::{confirm, publish, replaced};
pub use tend::keep;
pub(crate) use trouble::Hosting;
pub(crate) use write::Job;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::code::{CredentialFiles, Credentials, Remote};
use crate::config::Config;
use crate::run::Repository;
#[cfg(doc)]
use crate::run::RECORDS_REF;
#[cfg(doc)]
use crate::store::Store;
use trouble::Trouble;
#[cfg(doc)]
use turn::Line;

/// The branch of the records on the host.
pub const BRANCH: &str = "refs/heads/main";
/// The commit of a write the host has not confirmed yet.
pub(crate) const ASIDE: &str = "refs/canon/unsettled";
const TAKEN: &str = "refs/canon/taken";
const REPLACED: &str = "refs/canon/replaced/";
const CONFIRMED: &str = "refs/canon/confirmed/";
/// The code commits the records name, each under its own id.
const CODE: &str = "refs/canon/code/";
/// The branch that holds them on the host, one for all: a chain of empty commits, each with the one before as its first
/// parent and the commits it holds as the others. A mirror of the host carries branches and tags alone, and a ref for each
/// commit made the first push of 3,000 of them take minutes.
pub const PINS_BRANCH: &str = "refs/heads/pins";
/// [`PINS_BRANCH`] as the host was last known to have it.
const PINS: &str = "refs/canon/pins";
/// How many commits one commit of the chain holds at most.
const HELD_BY_ONE: usize = 500;
/// The tags for what a move of the host left behind: here, and on the host.
const TAGS: [(&str, &str); 2] = [
    (REPLACED, "refs/tags/replaced/"),
    (CONFIRMED, "refs/tags/confirmed/"),
];
/// There once the host had this repository's records.
const HOSTED: &str = ".git/canon-hosted";
/// Held by the one process that talks to the host about this repository.
const TURN: &str = ".git/canon-host.lock";
/// The trailer with the key of the call that wrote a commit.
const CALL: &str = "Canon-Call";
/// The trailer every write has, and an empty commit of [`Store::settle_aside`] has not.
const OPERATION: &str = "Canon-Operation";

/// How long one push may take. With the time to run canon and [`ASK`] a client waits for less than it gives a call.
const PUSH: Duration = Duration::from_secs(20);
/// How long the files of one write may take to the host, before its push. With the rest a client still waits for less than
/// it gives a call.
const FILES: Duration = Duration::from_secs(45);
/// How many writes one push takes at most.
const TOGETHER: usize = 10;
/// How long after the first of them another write may still start.
const GATHER: Duration = Duration::from_secs(2);
/// How long the host may take to say where its branch is.
const ASK: Duration = Duration::from_secs(10);
/// How long the host may take to send a state the server does not have.
const FETCH: Duration = Duration::from_mins(1);
/// How often the server looks at the host on its own.
const LOOK: Duration = Duration::from_mins(1);
/// How often the log repeats what nobody has confirmed.
const REPEAT: Duration = Duration::from_hours(1);

/// Where the records of the named repositories live.
#[derive(Debug, Clone)]
pub struct Host {
    /// With `{owner}` and `{name}`.
    url: String,
    /// `None`: without signing in.
    credentials: Option<Arc<dyn Credentials>>,
    named: BTreeSet<Repository>,
    /// [`GATHER`], unless [`Host::gathering`] says otherwise.
    gather: Duration,
}

impl Host {
    pub fn new(
        url: &str,
        credentials: Option<Arc<dyn Credentials>>,
        named: impl IntoIterator<Item = Repository>,
    ) -> Host {
        Host {
            url: url.to_string(),
            credentials,
            named: named.into_iter().collect(),
            gather: GATHER,
        }
    }

    /// The same host, whose shared push takes writes for `gather` after the first of them instead of two seconds.
    #[must_use]
    pub fn gathering(mut self, gather: Duration) -> Host {
        self.gather = gather;
        self
    }

    /// The host the settings name.
    pub fn of(config: &Config) -> Option<Host> {
        let records = config.records.as_ref()?;
        let files = CredentialFiles {
            username: records.username_file.clone(),
            secret: records.token_file.clone(),
        };
        Some(Host::new(
            &records.url,
            Some(Arc::new(files)),
            records.repositories.iter().cloned(),
        ))
    }

    /// The repositories whose records live here.
    pub fn named(&self) -> impl Iterator<Item = &Repository> {
        self.named.iter()
    }

    fn remote(&self, repository: &Repository) -> Result<Remote, Trouble> {
        let credential = self
            .credentials
            .as_ref()
            .map(|known| known.credential(repository.owner()))
            .transpose()
            .map_err(Trouble::Silent)?;
        Ok(Remote {
            url: self
                .url
                .replace("{owner}", repository.owner())
                .replace("{name}", repository.name()),
            credential,
        })
    }
}

fn log(event: &str, repository: &Repository, facts: &Value) {
    let mut line = json!({"event": event, "repository": repository.to_string()});
    if let (Some(line), Some(facts)) = (line.as_object_mut(), facts.as_object()) {
        line.extend(facts.clone());
    }
    eprintln!("{line}");
}

#[cfg(test)]
mod tests {
    use super::refs::{judge, Pushed};

    #[test]
    fn only_words_that_say_so_count_as_a_refusal() {
        for (said, expected) in [
            (" ! [rejected]        a -> main (stale info)", Pushed::Moved),
            (
                "remote: error: cannot lock ref 'refs/heads/main': is at b but expected a\n ! [remote rejected] a -> main (failed to update ref)",
                Pushed::Moved,
            ),
        ] {
            assert_eq!(judge(said), expected, "{said}");
        }
        let said = " ! [remote rejected] a -> main (pre-receive hook declined)";
        assert!(matches!(judge(said), Pushed::Refused(_)), "{said}");
        for said in [
            "fatal: unable to access 'http://h/a.git/': Failed to connect to h port 80",
            "fatal: Authentication failed for 'http://h/a.git/'",
            "error: RPC failed; curl 52 Empty reply from server\nfatal: the remote end hung up unexpectedly",
            "`git push` did not finish within 20 s and was stopped",
            "remote: this hook does not support tags\nfatal: the remote end hung up unexpectedly",
            "something git never said before",
        ] {
            assert!(matches!(judge(said), Pushed::Silent(_)), "{said}");
        }
    }
}
