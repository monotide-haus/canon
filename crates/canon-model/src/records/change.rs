//! The change record: its lifecycle state and the subjects it names.

#[cfg(doc)]
use super::Subject;
use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{ChangeId, SubjectId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A `Change`'s lifecycle state (proposal → tasks → archive).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeStatus {
    Proposed,
    InProgress,
    Completed,
    Archived,
}

/// A change: the top of the join spine's `change_id` row (change ↔
/// tasks ↔ specs). `subject_ids` links an imported plan change to every
/// durable [`Subject`] it was adopted under (0.18 D4: a change may belong
/// to several subjects; per-task subjects are out of scope). It is a
/// plain `pub` field left empty by [`Change::new`] and appended to by
/// `canon-cli`'s `subjects adopt` at adoption time (a plain field set
/// outside this crate), never derived
/// here. Skipped when empty, so an unadopted change carries no key.
///
/// # Old records
/// The ledger is append-only. A change written before 0.18 carries a
/// single `subject_id` string; it reads as a one-element `subject_ids`
/// ([`one_or_many_subjects`]) and is never rewritten. Renaming the field
/// is a format generation change on a kind whose `at` can be byte-stable
/// (plan import), so [`RecordKind::Change`] is at schema `2`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Change {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub change_id: ChangeId,
    pub title: String,
    pub summary: String,
    pub status: ChangeStatus,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        alias = "subject_id",
        deserialize_with = "one_or_many_subjects"
    )]
    pub subject_ids: Vec<SubjectId>,
}

impl Change {
    pub fn new(
        envelope: Envelope,
        change_id: ChangeId,
        title: impl Into<String>,
        summary: impl Into<String>,
        status: ChangeStatus,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Change);
        Self {
            envelope,
            change_id,
            title: title.into(),
            summary: summary.into(),
            status,
            subject_ids: Vec::new(),
        }
    }
}

/// [`Change::subject_ids`] from either wire form: the 0.18 list, or the
/// single `subject_id` string (or `null`) a pre-0.18 record carries
/// under the old key (the field's serde alias), read as a one-element
/// (or empty) list.
fn one_or_many_subjects<'de, D>(deserializer: D) -> Result<Vec<SubjectId>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(SubjectId),
        Many(Vec<SubjectId>),
    }
    Ok(match Option::<OneOrMany>::deserialize(deserializer)? {
        None => Vec::new(),
        Some(OneOrMany::One(id)) => vec![id],
        Some(OneOrMany::Many(ids)) => ids,
    })
}

impl CanonRecord for Change {
    const KIND: RecordKind = RecordKind::Change;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, round_trip_test};

    round_trip_test!(
        change_round_trips,
        Change::new(
            envelope(RecordKind::Change),
            ChangeId::parse("s1-state-model-join-spine").unwrap(),
            "S1",
            "join spine",
            ChangeStatus::InProgress
        )
    );

    round_trip_test!(change_with_subject_ids_round_trips, {
        let mut c = Change::new(
            envelope(RecordKind::Change),
            ChangeId::parse("s36-subject-domain-loop").unwrap(),
            "S36",
            "subject loop",
            ChangeStatus::InProgress,
        );
        c.subject_ids = vec![
            SubjectId::parse("subject-domain-loop").unwrap(),
            SubjectId::parse("editing").unwrap(),
        ];
        c
    });

    /// A change written before 0.18 carries one `subject_id` string. The
    /// ledger is append-only, so it must still read: as a one-element
    /// `subject_ids`, written back under the new key.
    #[test]
    fn a_pre_0_18_change_with_one_subject_id_reads_as_a_one_element_list() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "change",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "change_id": "refactor-core",
            "title": "Refactor core",
            "summary": "",
            "status": "in_progress",
            "subject_id": "perception"
        });
        let change: Change =
            serde_json::from_value(json).expect("a pre-0.18 change must deserialize");
        assert_eq!(
            change.subject_ids,
            vec![SubjectId::parse("perception").unwrap()]
        );
        let written = serde_json::to_value(&change).unwrap();
        assert_eq!(written["subject_ids"], serde_json::json!(["perception"]));
        assert!(
            written.get("subject_id").is_none(),
            "the old key is not written back"
        );
    }

    /// A malformed old `subject_id` fails the record, as a malformed list
    /// entry does: never read as "no subject".
    #[test]
    fn a_malformed_subject_id_in_either_form_fails_the_change() {
        let base = serde_json::json!({
            "schema": 1,
            "kind": "change",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "change_id": "refactor-core",
            "title": "Refactor core",
            "summary": "",
            "status": "in_progress"
        });
        for (key, value) in [
            ("subject_id", serde_json::json!("Not A Slug")),
            ("subject_ids", serde_json::json!(["ok", "Not A Slug"])),
        ] {
            let mut json = base.clone();
            json[key] = value;
            assert!(serde_json::from_value::<Change>(json).is_err(), "{key}");
        }
    }

    /// A pre-s36 `Change` (no subject key at all) still deserializes to
    /// an empty `subject_ids` and never reserializes a spurious
    /// `"subject_ids": []` — the additive-field bar this change is held
    /// to.
    #[test]
    fn change_without_subject_key_deserializes_empty_and_reserializes_without_the_key() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "change",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "change_id": "s1-state-model-join-spine",
            "title": "S1",
            "summary": "join spine",
            "status": "in_progress"
        });
        let change: Change = serde_json::from_value(json.clone()).unwrap();
        assert!(change.subject_ids.is_empty());
        assert_eq!(serde_json::to_value(&change).unwrap(), json);
    }
}
