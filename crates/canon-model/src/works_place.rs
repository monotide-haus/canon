//! What a canon server tells the `canon` it runs about the works: where their database is and which repositories it covers.
//! One definition for both sides. Without it canon uses the database of the repository it runs in.

use chrono::{DateTime, Utc};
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
        assert!(!place.repeat && place.seen.is_empty());
        assert_eq!(serde_json::to_string(&place).unwrap(), text);
    }
}
