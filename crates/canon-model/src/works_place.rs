//! What a canon server tells the `canon` it runs about the works: where their database is and which repositories it covers.
//! One definition for both sides. Without it canon uses the database of the repository it runs in.
//!
//! And what canon tells the server back, when it is asked: which works a run changed, and what its answer stands on
//! ([`WorksNote`]). The server gives an answer of `works get` again for as long as nothing it stands on moved.

use std::collections::BTreeSet;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

/// The environment variable that holds a [`WorksPlace`] as JSON.
pub const WORKS_ENV: &str = "CANON_WORKS";

/// The value of [`WORKS_ENV`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorksPlace {
    /// The database, as an absolute path.
    pub db: String,
    /// The name of the repository the operation runs in, as `<owner>/<name>`. It is one of `repositories`.
    pub here: String,
    /// The folder the events of private works are kept in, as an absolute path. Absent where no backup folder is set: private
    /// works are refused there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private: Option<String>,
    /// Every repository of the server, those the caller may not read included.
    pub repositories: Vec<CoveredRepository>,
    /// Whether the records hold what an earlier call with the same key wrote. The run then records nothing and gives that answer
    /// again. When it is false the server kept nothing of an earlier call, whatever the database says of the key.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
    /// The sessions that called the server since it last handed them on, for the run to note.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen: Vec<SeenSession>,
    /// What the run reads of `here`: the commit of its code and that of its records, which stay as they are until the run ends.
    /// The database notes it once it holds all of that, so that the next run told the same looks for nothing that changed.
    /// Absent when the run may find something else there, as one that writes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Whether the run ends its stderr with a [`WorksNote`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asks: bool,
    /// A merged pull request of `here` the server was told of, for `works-index` to note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<MergedPull>,
}

/// A merge, as its delivery told it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MergedPull {
    pub number: u64,
    /// The commit of the merge.
    pub rev: String,
    /// The branch that was merged, when it is one of the repository itself; absent for the branch of a fork, and where the
    /// delivery does not say whose it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// When the server received the delivery.
    pub heard_at: DateTime<Utc>,
}

/// Comes before the [`WorksNote`] on stderr, which it ends. JSON escapes the character, so the last one there is this one.
const NOTE_MARK: char = '\u{1e}';

/// What a run says to the server that [asked](WorksPlace::asks), and to nobody else. A run that says nothing was cut off: the
/// server then takes it that everything changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct WorksNote {
    /// More changed than is named here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub everything: bool,
    /// The works this run changed, in the records or in the database.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub works: Vec<ChangedWork>,
    /// Whether what the database holds of this repository's roadmap changed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub roadmap: bool,
    /// The sessions that have something to be told since this run.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<NamedSession>,
    /// Any session that holds a work may have something to be told since this run.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub anybody: bool,
    /// Every session that holds a work or has something to be told. `works-index` says them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holding: Option<Vec<NamedSession>>,
    /// What the answer of `works get` stands on. Absent when it is for this one call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<AnswerGround>,
}

/// One session of one actor.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NamedSession {
    pub actor: String,
    pub session: String,
}

/// A work that changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangedWork {
    pub repository: String,
    pub id: String,
    /// What it is about, as [`AnswerGround::items`] spells it, before the change and after it. Absent when only its draft or its
    /// holder changed, which shows in its own answer alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<BTreeSet<String>>,
}

/// What an answer of `works get` was computed from, beside the records and the code of its own repository.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct AnswerGround {
    /// The work, and the repository it was opened in.
    pub repository: String,
    pub id: String,
    /// The items whose works it looked at, as `<owner>/<name>:<item>`; before a directive and an address the name is empty.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub items: BTreeSet<String>,
    /// The other repositories whose roadmaps it asked.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub roadmaps: BTreeSet<String>,
    /// Whether it looked at works that no item names, and at evidence.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub all_works: bool,
    /// Whether it looked for the commit that merged a branch.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub branches: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<ShownHolder>,
}

/// Who holds the work of an answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShownHolder {
    pub session: NamedSession,
    /// His last call, in seconds since 1970.
    pub seen: i64,
    /// He is silent after more than so many seconds without one.
    pub silent_after: i64,
    /// Whether the answer calls him silent.
    pub silent: bool,
    /// Where stdout shows `seen`, as [`shown_time`] writes it: the first byte, and the first one after it. Absent when it does
    /// not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<(usize, usize)>,
}

impl ShownHolder {
    /// Whether no call came from him for too long at `now`, in seconds since 1970.
    #[must_use]
    pub fn is_silent(&self, now: i64) -> bool {
        now - self.seen > self.silent_after
    }
}

/// A time as the answers about works show it: UTC, in whole seconds.
#[must_use]
pub fn shown_time(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

impl WorksNote {
    /// The end of the stderr of a run that was asked.
    ///
    /// # Errors
    /// It does not serialize.
    pub fn line(&self) -> serde_json::Result<String> {
        Ok(format!("{NOTE_MARK}{}\n", serde_json::to_string(self)?))
    }

    /// Takes the note off the end of `stderr`; `None` when there is none that reads.
    pub fn take(stderr: &mut String) -> Option<WorksNote> {
        let at = stderr.rfind(NOTE_MARK)?;
        let note = serde_json::from_str(&stderr[at + NOTE_MARK.len_utf8()..]).ok();
        stderr.truncate(at);
        note
    }
}

/// When a session last called the server, whatever it asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SeenSession {
    pub actor: String,
    pub session: String,
    pub at: DateTime<Utc>,
}

/// One repository of the server, as the caller may use it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CoveredRepository {
    /// `<owner>/<name>`.
    pub name: String,
    /// Whether the caller may read it. Of the others an answer says only how many there are.
    pub readable: bool,
    /// Whether the caller may write in it, which is what the content of a private work takes.
    pub writable: bool,
    /// Whether it is a repository of records alone, without code: its works are for other repositories.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub without_code: bool,
    /// Why the server did not bring it up to date in the database before this run; absent when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_ready: Option<String>,
    /// Local filesystem checkout path of this repository on the server (set only when `readable == true`, scrubbed from user output) (0.83).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_reads_as_it_was_written_and_leaves_out_what_is_not_set() {
        let text = r#"{"db":"/data/works.db","here":"acme/widget","repositories":[{"name":"acme/widget","readable":true,"writable":true},{"name":"acme/other","readable":false,"writable":false,"withoutCode":true,"notReady":"it took too long"}]}"#;
        let place: WorksPlace = serde_json::from_str(text).unwrap();
        assert_eq!(place.private, None);
        assert_eq!(
            place.repositories[1].not_ready.as_deref(),
            Some("it took too long")
        );
        assert!(!place.repeat && !place.asks && place.seen.is_empty());
        assert_eq!(serde_json::to_string(&place).unwrap(), text);
    }

    #[test]
    fn a_note_is_taken_off_the_end_of_what_a_run_said_and_one_that_was_cut_off_is_none() {
        let note = WorksNote {
            works: vec![ChangedWork {
                repository: "acme/widget".to_string(),
                id: "w\u{1e}1".to_string(),
                items: Some(BTreeSet::from([":directive:1".to_string()])),
            }],
            ..WorksNote::default()
        };
        let said = "a warning with \u{1e} in it\n";
        let mut stderr = format!("{said}{}", note.line().unwrap());
        assert_eq!(WorksNote::take(&mut stderr), Some(note.clone()));
        assert_eq!(stderr, said);
        let mut cut = note.line().unwrap();
        cut.truncate(cut.len() - 4);
        assert_eq!(WorksNote::take(&mut cut), None);
        assert_eq!(WorksNote::take(&mut String::new()), None);
    }
}
