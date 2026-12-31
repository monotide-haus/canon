//! Retry safety for the ledger-appending writes (0.21 D5).
//!
//! `evidence add` and `reviews scenario` append a record stamped with the current
//! time, so a caller that repeats a call (a lost response, a timeout, an
//! agent that is not sure the first one landed) used to write a second,
//! identical record. [`repeats_latest`] finds that case: the newest record of
//! the same subject already says exactly what the new one would say, ignoring
//! only what the write itself stamps (`at`, and the `run_seq` and
//! `staging_id` a promotion adds). The caller then writes nothing and reports
//! the existing record with `meta.unchanged: true`.
//!
//! A repeat is also not a repeat when something was recorded about the
//! existing record after it: a review pins the evidence it saw, so evidence
//! added again after a review is deliberate (it supersedes what the review
//! saw and names the re-pin), whatever its content. `followed_by` names that
//! later record kind.
//!
//! Only the *latest* record of a subject counts. A record that differs in
//! between (a divergent verdict, then a faithful one again) is a new fact and
//! is written, so the ledger keeps every change of state and drops only the
//! repeat of the current one.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::{RawRecord, RecordKind};
use canon_store::git_tier::GitTier;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

/// Keys a write or a promotion stamps; they never make two records differ. The notes of advisory mode (0.62) and of an approval
/// that held past an edit (0.62.2) are such: they say how the record was let through, not what it says.
const STAMPED: [&str; 8] = [
    "at",
    "first_fixed",
    "digest",
    "run_seq",
    "staging_id",
    "operation_id",
    crate::advisory::KEY,
    "approval_carried",
];

/// A review is stamped with the ULID of the run that wrote it (0.30), as it is
/// with the time: the same review run again is a repeat, whatever id the new
/// run made. The fixes it was the look at (0.68) are canon's own note on it. A finding's `review_id` is an argument, so it is never stamped.
const REVIEW_STAMPED: [&str; 8] = [
    "at",
    "digest",
    "run_seq",
    "staging_id",
    "operation_id",
    "review_id",
    "fixes_seen",
    crate::advisory::KEY,
];
fn stamped_keys(kind: RecordKind) -> &'static [&'static str] {
    if kind == RecordKind::Review {
        &REVIEW_STAMPED
    } else {
        &STAMPED
    }
}

/// Where a written record lives, as a report says it: the staged location and
/// the ledger path once promoted (`null` where absent).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Landing {
    pub staged: Option<String>,
    pub committed: Option<String>,
}

/// Where an identical, already-written record lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Existing {
    /// Staging location (`_staging/` relative), when the record is still staged.
    pub staged: Option<String>,
    /// Ledger-relative path, once the record is committed.
    pub committed: Option<String>,
}

impl Existing {
    /// The `staged`/`committed` pair a write reports (`null` where absent).
    pub(crate) fn landing(&self) -> Landing {
        Landing {
            staged: self.staged.clone(),
            committed: self.committed.clone(),
        }
    }

    /// Human wording for where the record already is.
    pub(crate) fn describe(&self) -> String {
        match (&self.committed, &self.staged) {
            (Some(path), _) => format!("committed as {path}"),
            (None, Some(path)) => format!("staged at {path} (`canon gate promote` commits it)"),
            (None, None) => "recorded".to_string(),
        }
    }
}

fn comparable(body: &Value, stamped: &[&str]) -> Value {
    let mut body = body.clone();
    if let Some(object) = body.as_object_mut() {
        for key in stamped {
            object.remove(*key);
        }
        // `evidence.approval.operation_id` is minted per write to correlate the
        // companion PREMIS preservation event; a retry mints a new id over the
        // same approval payload and must still match the latest record.
        if let Some(approval) = object.get_mut("approval").and_then(Value::as_object_mut) {
            approval.remove("operation_id");
        }
        // How the session was known (0.69) is no news about its subject: the same record in the same session is a
        // repeat, also of one written before it was recorded.
        if let Some(actor) = object.get_mut("actor").and_then(Value::as_object_mut) {
            actor.remove("session_origin");
        }
    }
    body
}

fn at_of(body: &Value) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    body.get("at")
        .and_then(Value::as_str)
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
}

/// Every parsed record under `<root>/kind=<kind>/`, with the path of its file
/// relative to `root`. Unreadable files and files that are no JSON are
/// skipped: this only looks for a repeat, and the gate reports malformed
/// records itself. A record a process has read before is not read again
/// ([`GitTier::read_body`]), so the elements of a batch share one read.
fn records_under(root: &Path, kind: RecordKind) -> Vec<(String, Arc<RawRecord>)> {
    fn walk(tier: &GitTier, kind: RecordKind, dir: &Path, out: &mut Vec<(String, Arc<RawRecord>)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                walk(tier, kind, &path, out);
            } else if file_type.is_file() && path.extension().is_some_and(|e| e == "json") {
                let Ok(relative) = path.strip_prefix(tier.root()) else {
                    continue;
                };
                if let Some(record) = tier.read_body(kind, relative) {
                    out.push((relative.display().to_string(), record));
                }
            }
        }
    }
    let tier = GitTier::new(root);
    if kind == RecordKind::Evidence {
        // one file holds many records, and the store's own read tells which of them count
        return tier.read_located(kind).map_or_else(
            |_| Vec::new(),
            |(found, _)| {
                found
                    .into_iter()
                    .map(|(path, record)| (path.display().to_string(), record))
                    .collect()
            },
        );
    }
    let mut out = Vec::new();
    walk(
        &tier,
        kind,
        &root.join(format!("kind={}", kind.as_str())),
        &mut out,
    );
    out
}

/// A later record kind and the test for a record of it that makes a write deliberate.
type FollowedBy<'a> = (RecordKind, &'a dyn Fn(&Value) -> bool);

/// The existing record that `body` would repeat, if any.
///
/// `subject` says whether a stored record belongs to the same subject as
/// `body` (the same scenario, the same reviewer, …). Among the records of
/// that subject in the committed ledger (`ledger_root`) and, when `staging`
/// is given, its staging area, the newest one is compared with `body`
/// ignoring [`STAMPED`] keys; `Some` only when they are equal.
///
/// `followed_by` is `(kind, matches)`: a record of that kind that matches and
/// is newer than the existing record means the write is deliberate, not a
/// repeat.
pub(crate) fn repeats_latest(
    ledger_root: &Path,
    staging: Option<&Path>,
    kind: RecordKind,
    body: &Value,
    subject: impl Fn(&Value) -> bool,
    followed_by: Option<FollowedBy<'_>>,
) -> Option<Existing> {
    let corpus = RepeatCorpus::read(
        ledger_root,
        staging,
        kind,
        followed_by.map(|(later_kind, _)| later_kind),
    );
    corpus.repeats(body, subject, followed_by.map(|(_, matches)| matches))
}

/// [`repeats_latest`] with no following kind, over the committed record files `committed` alone: those the question can
/// be about, told apart by the caller (#374).
pub(crate) fn repeats_latest_in(
    committed: &[PathBuf],
    ledger_root: &Path,
    staging: Option<&Path>,
    kind: RecordKind,
    body: &Value,
    subject: impl Fn(&Value) -> bool,
) -> Option<Existing> {
    let tier = GitTier::new(ledger_root);
    let found = committed
        .iter()
        .filter_map(|file| {
            let relative = file.strip_prefix(tier.root()).ok()?;
            let record = tier.read_body(kind, relative)?;
            Some((relative.display().to_string(), record))
        })
        .collect();
    RepeatCorpus::of(found, staging, kind, None).repeats(body, subject, None)
}

/// What [`repeats_latest`] reads, read once: every record of one kind in
/// the ledger and in staging, and, the first time a stored record equals
/// the body asked about, every record of the kind that can follow it. A
/// caller that asks about several bodies before it writes any of them reads
/// the corpus once and asks [`Self::repeats`] for each; the answers are the
/// ones [`repeats_latest`] gives one by one, because nothing is written
/// between the questions.
pub(crate) struct RepeatCorpus {
    /// Committed records, then staged ones: the order the newest is picked in.
    stored: Vec<(Existing, Arc<RawRecord>)>,
    /// The keys that do not make two records of this kind differ.
    stamped: &'static [&'static str],
    /// Where the following kind is read from, and what was read.
    later_source: Option<(std::path::PathBuf, RecordKind)>,
    later: std::sync::OnceLock<Vec<(String, Arc<RawRecord>)>>,
}

impl RepeatCorpus {
    pub(crate) fn read(
        ledger_root: &Path,
        staging: Option<&Path>,
        kind: RecordKind,
        later_kind: Option<RecordKind>,
    ) -> Self {
        let later = later_kind.map(|later| (ledger_root.to_path_buf(), later));
        Self::of(records_under(ledger_root, kind), staging, kind, later)
    }

    /// [`Self::read`] over the records picked for the subjects asked about: `committed` of `kind`, and the files of the
    /// kind that can follow it.
    pub(crate) fn picked(
        ledger_root: &Path,
        staging: &Path,
        kind: RecordKind,
        committed: &[(PathBuf, Arc<RawRecord>)],
        (later_kind, later_files): (RecordKind, &[PathBuf]),
    ) -> Self {
        let tier = GitTier::new(ledger_root);
        let later: Vec<(String, Arc<RawRecord>)> = later_files
            .iter()
            .filter_map(|file| {
                let relative = file.strip_prefix(tier.root()).ok()?;
                let record = tier.read_body(later_kind, relative)?;
                Some((relative.display().to_string(), record))
            })
            .collect();
        let committed = committed
            .iter()
            .map(|(path, record)| (path.display().to_string(), Arc::clone(record)))
            .collect();
        let corpus = Self::of(committed, Some(staging), kind, None);
        Self {
            later: std::sync::OnceLock::from(later),
            ..corpus
        }
    }

    /// [`Self::read`] with the committed records at hand.
    fn of(
        committed: Vec<(String, Arc<RawRecord>)>,
        staging: Option<&Path>,
        kind: RecordKind,
        later_source: Option<(PathBuf, RecordKind)>,
    ) -> Self {
        let mut stored: Vec<(Existing, Arc<RawRecord>)> = committed
            .into_iter()
            .map(|(path, record)| {
                (
                    Existing {
                        staged: None,
                        committed: Some(path),
                    },
                    record,
                )
            })
            .collect();
        if let Some(staging) = staging {
            stored.extend(
                records_under(staging, kind)
                    .into_iter()
                    .map(|(path, record)| {
                        (
                            Existing {
                                staged: Some(path),
                                committed: None,
                            },
                            record,
                        )
                    }),
            );
        }
        Self {
            stored,
            stamped: stamped_keys(kind),
            later_source,
            later: std::sync::OnceLock::new(),
        }
    }

    /// [`repeats_latest`]'s answer for `body`, from the records read.
    pub(crate) fn repeats(
        &self,
        body: &Value,
        subject: impl Fn(&Value) -> bool,
        followed_by: Option<&dyn Fn(&Value) -> bool>,
    ) -> Option<Existing> {
        let mut latest: Option<&(Existing, Arc<RawRecord>)> = None;
        for candidate in &self.stored {
            if !subject(&candidate.1.0) {
                continue;
            }
            if latest.is_none_or(|(_, held)| at_of(&candidate.1.0) >= at_of(&held.0)) {
                latest = Some(candidate);
            }
        }
        let (existing, stored) = latest?;
        if comparable(&stored.0, self.stamped) != comparable(body, self.stamped) {
            return None;
        }
        if let Some(matches) = followed_by {
            let stored_at = at_of(&stored.0);
            let later = self.later.get_or_init(|| {
                self.later_source
                    .as_ref()
                    .map_or_default(|(root, kind)| records_under(root, *kind))
            });
            if later
                .iter()
                .any(|(_, later)| matches(&later.0) && at_of(&later.0) > stored_at)
            {
                return None;
            }
        }
        Some(existing.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, relative: &str, body: &Value) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, serde_json::to_vec(body).unwrap()).unwrap();
    }

    fn rec(at: &str, verdict: &str) -> Value {
        serde_json::json!({ "scenario_id": "s", "at": at, "verdict": verdict })
    }

    #[test]
    fn only_the_newest_record_of_the_subject_counts() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path();
        write(
            ledger,
            "kind=finding/a.json",
            &rec("2026-01-01T00:00:00Z", "faithful"),
        );
        let same_subject = |v: &Value| v["scenario_id"] == "s";
        assert!(
            repeats_latest(
                ledger,
                None,
                RecordKind::Finding,
                &rec("2026-02-01T00:00:00Z", "faithful"),
                same_subject,
                None
            )
            .is_some()
        );
        assert!(
            repeats_latest(
                ledger,
                None,
                RecordKind::Finding,
                &rec("2026-02-01T00:00:00Z", "divergent"),
                same_subject,
                None
            )
            .is_none()
        );

        // A different record landed in between: the old identical one no longer counts.
        write(
            ledger,
            "kind=finding/b.json",
            &rec("2026-01-02T00:00:00Z", "divergent"),
        );
        assert!(
            repeats_latest(
                ledger,
                None,
                RecordKind::Finding,
                &rec("2026-02-01T00:00:00Z", "faithful"),
                same_subject,
                None
            )
            .is_none()
        );
    }

    #[test]
    fn promotion_stamps_and_the_staging_area_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path();
        let mut committed = rec("2026-01-01T00:00:00Z", "faithful");
        committed["run_seq"] = serde_json::json!(3);
        committed["staging_id"] = serde_json::json!("abc");
        write(ledger, "kind=finding/a.json", &committed);
        let found = repeats_latest(
            ledger,
            None,
            RecordKind::Finding,
            &rec("2026-02-01T00:00:00Z", "faithful"),
            |_| true,
            None,
        )
        .unwrap();
        assert_eq!(found.committed.as_deref(), Some("kind=finding/a.json"));

        let staging = ledger.join("_staging");
        write(
            &staging,
            "kind=finding/b.json",
            &rec("2026-03-01T00:00:00Z", "faithful"),
        );
        let found = repeats_latest(
            ledger,
            Some(&staging),
            RecordKind::Finding,
            &rec("2026-04-01T00:00:00Z", "faithful"),
            |_| true,
            None,
        )
        .unwrap();
        assert_eq!(found.staged.as_deref(), Some("kind=finding/b.json"));
    }

    #[test]
    fn a_later_record_that_depends_on_it_makes_the_write_deliberate() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path();
        write(
            ledger,
            "kind=finding/a.json",
            &rec("2026-01-01T00:00:00Z", "faithful"),
        );
        let body = rec("2026-03-01T00:00:00Z", "faithful");
        let dependent = |v: &Value| v["scenario_id"] == "s";
        let followed = Some((RecordKind::Review, &dependent as &dyn Fn(&Value) -> bool));
        assert!(
            repeats_latest(ledger, None, RecordKind::Finding, &body, |_| true, followed).is_some(),
            "nothing followed it yet"
        );
        write(
            ledger,
            "kind=review/r.json",
            &rec("2026-02-01T00:00:00Z", "x"),
        );
        assert!(
            repeats_latest(ledger, None, RecordKind::Finding, &body, |_| true, followed).is_none(),
            "a review landed after it"
        );
    }
}
