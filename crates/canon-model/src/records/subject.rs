//! The subject record: the durable product unit, its status, reopening and status waivers.

use super::present_value;
#[cfg(doc)]
use super::{Change, Scenario, Task};
use crate::envelope::{Actor, CanonRecord, Envelope, PassedRefusal, RecordKind};
use crate::ids::{is_kebab_slug, ChangeId, RoleId, SubjectId};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A `Subject`'s lifecycle (s36 design D1): the states a product unit
/// moves through, `proposed → specced → building → verifying → shipped
/// → retired`, plus explicit exception states `adopted` and `hotfixed`.
/// Transitions are policy-gated at the CLI/gate layer; this enum owns
/// only the closed set and its stable snake_case wire spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SubjectStatus {
    Proposed,
    Specced,
    Building,
    Verifying,
    Shipped,
    Adopted,
    Hotfixed,
    Retired,
}

/// Honest lifecycle step projection for a subject (`done` / `current` / `todo` / `skipped`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Done,
    Current,
    Todo,
    Skipped,
}

/// One lifecycle step and its projected state on a subject.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SubjectStepStatus {
    pub step: String,
    pub state: StepState,
}

/// Exception-status metadata recorded when a subject enters `hotfixed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HotfixInfo {
    /// Lifecycle status before entering `hotfixed` (restored once PIR completes).
    pub prior_status: SubjectStatus,
    /// Optional hotfix change id whose review and evidence must pass for PIR restoration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_id: Option<ChangeId>,
    /// Deadline by which the post-incident review must complete (`<= 7` days from entry).
    pub pir_due_at: DateTime<Utc>,
    /// One-line operator reason for the hotfix.
    pub reason: String,
    /// Actor that entered the hotfix state.
    pub actor: Actor,
}

/// Validate a [`Subject`]'s `domain` at parse: SHAPE only — a kebab-case
/// slug (s36 design D2). The CLOSED base domain vocabulary (`planning`,
/// `design`, `dev`, `data`, `test`) lives in the `canon/vocab` plugin
/// (S10) and is extended per-repo there; canon-model deliberately does
/// NOT encode which domains a repo activates — it validates the slug
/// shape and nothing more. A PRESENT-but-malformed domain fails this record's
/// whole `Deserialize` (→ malformed, never silently kept); an absent
/// `domain` is a missing required field, also a hard error.
fn deserialize_domain_slug<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    if !is_kebab_slug(&s) {
        return Err(serde::de::Error::custom(format!(
            "subject domain {s:?} is not a kebab-case slug (`[a-z0-9]+(-[a-z0-9]+)*`)"
        )));
    }
    Ok(s)
}

/// A subject (join-spine `subject_id` row: subject ↔ change ↔ scenario)
/// — the durable product/management unit a team plans, designs, builds,
/// and measures across many changes (s36, the reviewed 13th kind). A
/// by-id kind like [`Change`]: flat Hive partition, no mandatory
/// `scenario_id`. `domain` is a validated-shape-only kebab slug (see
/// [`deserialize_domain_slug`] — the closed vocabulary lives in
/// `canon/vocab`, not here); `owner_role` names the accountable role;
/// `change_ids` accumulates as plan changes are adopted
/// (additive-empty by default, so a freshly-authored subject with no
/// links yet is still a valid, minimal record). One change may be listed
/// by several subjects (0.18 D4); the change's own
/// [`Change::subject_ids`] lists each of them, and readers join a
/// subject to its changes from both sides.
///
/// The scenario side of the join lives on [`Scenario::subject_id`], set
/// by `canon inventory sync` from each scenario's `@subject:<id>` tag —
/// the spec corpus is the one place that link is authored. A subject
/// carries no copy of it: a second, separately-written list is exactly
/// what drifted (never populated, so every reader saw zero scenarios and
/// the ship gate passed on an empty set). Records written before that
/// list was removed still deserialize; the stale key is ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Subject {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub subject_id: SubjectId,
    pub title: String,
    pub summary: String,
    #[serde(deserialize_with = "deserialize_domain_slug")]
    pub domain: String,
    pub status: SubjectStatus,
    pub owner_role: RoleId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub change_ids: Vec<ChangeId>,
    /// The accountable waiver this record's status transition was let
    /// through under, when `review-missing` refused it and
    /// the operator passed `canon subjects move --override-reason`.
    /// Skipped when absent, so every subject written without one stays
    /// byte-identical on the wire. Each `canon subjects move` write
    /// clears it and sets it again only when it waives something, so a
    /// waiver never outlives the status it was granted for.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub status_override: Option<StatusOverride>,
    /// Who reopened this subject from `shipped` to `verifying`, and why
    /// (0.18 D3, `canon subjects move <id> --to verifying --reason`). Set
    /// only on the record that reopens; every other `canon subjects
    /// move` write clears it, like [`Self::status_override`]. Skipped
    /// when absent, so every other subject stays byte-identical.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub reopen: Option<Reopen>,
    /// The note an operator gave the transition that wrote this record
    /// (`canon subjects move <id> --to <state> --reason`, 0.21.1), on
    /// any transition; a reopen records it here too, next to
    /// [`Self::reopen`]. Every `canon subjects move` write clears it
    /// and sets it again only when given a `--reason`. Skipped when
    /// absent, so every other subject stays byte-identical.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub status_reason: Option<StatusReason>,
    /// The briefs edited after their approval that this move went past (0.62.2): the code, the change and what changed.
    /// Every `canon subjects move` write clears it. Skipped when empty, and an older canon ignores it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approval_carried: Vec<PassedRefusal>,
    /// Hotfix exception metadata, present only while `status == SubjectStatus::Hotfixed`.
    /// Cleared on every transition out of `hotfixed` and skipped when absent so non-hotfix records stay byte-identical.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub hotfix: Option<HotfixInfo>,
}

/// A recorded transition note (see [`Subject::status_reason`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StatusReason {
    /// The operator's reason, verbatim (one line).
    pub reason: String,
    /// Who gave it.
    pub actor: Actor,
}

/// A recorded reopen of a shipped subject (see [`Subject::reopen`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Reopen {
    /// The operator's reason, verbatim (one line).
    pub reason: String,
    /// The approved change the follow-up work goes into: the subject's
    /// newest adopted change when it reopened. Absent when it adopted
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<ChangeId>,
    /// Who reopened it.
    pub actor: Actor,
}

/// A recorded waiver of the `review-missing` status guard
/// (see [`Subject::status_override`]). `canon gate check` reports a gap
/// as an advisory naming this waiver only when it matches one of
/// `waived` exactly, and only while the subject stays at `to`. A gap that
/// appears later (a new blocker, a newly tagged scenario) is not covered
/// and stays a violation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StatusOverride {
    /// The status the transition moved to under this waiver.
    pub to: SubjectStatus,
    /// The operator's reason, verbatim (one line).
    pub reason: String,
    /// Exactly the guard violations this waiver let through, sorted.
    pub waived: Vec<WaivedViolation>,
    /// Who waived it.
    pub actor: Actor,
}

/// One violation a [`StatusOverride`] let through: the gate failure
/// class (`unreviewed-promotion`, `open-blocker`) and the violation's
/// subject (a scenario id, or `<change_id>#<round>.<seq>` for a
/// blocker), as `canon gate check` prints them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct WaivedViolation {
    pub class: String,
    pub subject: String,
}

impl StatusOverride {
    /// Whether this waiver recorded the violation `(class, subject)`.
    pub fn covers(&self, class: &str, subject: &str) -> bool {
        self.waived
            .iter()
            .any(|w| w.class == class && w.subject == subject)
    }
}

impl Subject {
    pub fn new(
        envelope: Envelope,
        subject_id: SubjectId,
        title: impl Into<String>,
        summary: impl Into<String>,
        domain: impl Into<String>,
        status: SubjectStatus,
        owner_role: RoleId,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Subject);
        let domain = domain.into();
        debug_assert!(
            is_kebab_slug(&domain),
            "Subject.domain must be a kebab-case slug"
        );
        Self {
            envelope,
            subject_id,
            title: title.into(),
            summary: summary.into(),
            domain,
            status,
            owner_role,
            change_ids: Vec::new(),
            status_override: None,
            reopen: None,
            status_reason: None,
            approval_carried: Vec::new(),
            hotfix: None,
        }
    }

    /// Builder for the adopted-change links — `Subject::new`'s own
    /// signature stays unchanged (mirrors [`Task::with_scenario_refs`]).
    pub fn with_change_ids(mut self, change_ids: Vec<ChangeId>) -> Self {
        self.change_ids = change_ids;
        self
    }
}

impl CanonRecord for Subject {
    const KIND: RecordKind = RecordKind::Subject;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, round_trip_test};

    round_trip_test!(subject_with_reopen_round_trips, {
        let mut s = Subject::new(
            envelope(RecordKind::Subject),
            SubjectId::parse("payments").unwrap(),
            "payments",
            "billing subject",
            "planning",
            SubjectStatus::Verifying,
            RoleId::parse("planner").unwrap(),
        );
        s.reopen = Some(Reopen {
            reason: "follow-up: refunds round to cents".to_string(),
            change: Some(ChangeId::parse("add-refunds").unwrap()),
            actor: Actor::new_unattributed("lead"),
        });
        s
    });

    round_trip_test!(
        subject_round_trips,
        Subject::new(
            envelope(RecordKind::Subject),
            SubjectId::parse("subject-domain-loop").unwrap(),
            "subject-domain loop",
            "the durable product unit",
            "dev",
            SubjectStatus::Building,
            RoleId::parse("implementer").unwrap(),
        )
        .with_change_ids(vec![ChangeId::parse("s36-subject-domain-loop").unwrap()])
    );

    round_trip_test!(
        subject_without_links_round_trips,
        Subject::new(
            envelope(RecordKind::Subject),
            SubjectId::parse("payments").unwrap(),
            "payments",
            "billing subject",
            "planning",
            SubjectStatus::Proposed,
            RoleId::parse("planner").unwrap(),
        )
    );

    /// A subject written while `scenario_ids` was still a field reads
    /// back: consumer ledgers keep that key forever (append-only), and a
    /// read failure would drop the subject from every report and gate.
    #[test]
    fn a_subject_carrying_the_removed_scenario_ids_key_still_deserializes() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "subject",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "subject_id": "payments",
            "title": "payments",
            "summary": "billing subject",
            "domain": "planning",
            "status": "verifying",
            "owner_role": "planner",
            "scenario_ids": ["world.subject-loop.01"]
        });
        let subject: Subject =
            serde_json::from_value(json).expect("legacy subject must still deserialize");
        assert_eq!(subject.status, SubjectStatus::Verifying);
        assert!(
            serde_json::to_value(&subject)
                .unwrap()
                .get("scenario_ids")
                .is_none(),
            "the stale key is not written back"
        );
    }

    round_trip_test!(subject_with_status_override_round_trips, {
        let mut s = Subject::new(
            envelope(RecordKind::Subject),
            SubjectId::parse("payments").unwrap(),
            "payments",
            "billing subject",
            "planning",
            SubjectStatus::Verifying,
            RoleId::parse("planner").unwrap(),
        );
        s.status_override = Some(StatusOverride {
            to: SubjectStatus::Verifying,
            reason: "reviewer out until Monday; tracked in #42".to_string(),
            waived: vec![
                WaivedViolation {
                    class: "open-blocker".to_string(),
                    subject: "c-demo#1.1".to_string(),
                },
                WaivedViolation {
                    class: "unreviewed-promotion".to_string(),
                    subject: "world.demo.01".to_string(),
                },
            ],
            actor: Actor::new_unattributed("lead"),
        });
        s
    });

    /// A waiver covers exactly the `(class, subject)` pairs it recorded:
    /// another subject of the same class, or the same subject under
    /// another class, is not covered.
    #[test]
    fn a_status_override_covers_only_its_recorded_violations() {
        let waiver = StatusOverride {
            to: SubjectStatus::Verifying,
            reason: "r".to_string(),
            waived: vec![WaivedViolation {
                class: "unreviewed-promotion".to_string(),
                subject: "world.demo.01".to_string(),
            }],
            actor: Actor::new_unattributed("lead"),
        };
        assert!(waiver.covers("unreviewed-promotion", "world.demo.01"));
        assert!(!waiver.covers("unreviewed-promotion", "world.demo.02"));
        assert!(!waiver.covers("open-blocker", "world.demo.01"));
    }

    /// A subject with no waiver carries no `status_override` key, so a
    /// record written before the field existed reads back and reserializes
    /// byte-identically (same content digest). A present `null` is
    /// malformed, never read as "no waiver".
    #[test]
    fn a_subject_without_status_override_is_byte_identical_and_a_null_one_is_refused() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "subject",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "subject_id": "payments",
            "title": "payments",
            "summary": "billing subject",
            "domain": "planning",
            "status": "verifying",
            "owner_role": "planner",
            "change_ids": ["s36-subject-domain-loop"]
        });
        let subject: Subject =
            serde_json::from_value(json.clone()).expect("a pre-0.12 subject must deserialize");
        assert_eq!(subject.status_override, None);
        assert_eq!(
            serde_json::to_value(&subject).unwrap(),
            json,
            "no waiver must not add a key on reserialize"
        );

        let mut with_null = json;
        with_null["status_override"] = serde_json::Value::Null;
        assert!(
            serde_json::from_value::<Subject>(with_null).is_err(),
            "a present null waiver must fail, not read as absent"
        );
    }

    /// A `Subject` whose `domain` is present but not a kebab slug fails
    /// this record's whole `Deserialize` (design D2: validated shape
    /// only, but a malformed shape is never silently kept) — the
    /// closed vocabulary itself is `canon/vocab`'s (S10) concern, not
    /// this crate's.
    #[test]
    fn subject_with_malformed_domain_fails_to_deserialize() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "subject",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "subject_id": "subject-domain-loop",
            "title": "t",
            "summary": "s",
            "domain": "Not A Slug",
            "status": "building",
            "owner_role": "implementer"
        });
        serde_json::from_value::<Subject>(json).unwrap_err();
    }

    round_trip_test!(subject_with_hotfix_round_trips, {
        let mut s = Subject::new(
            envelope(RecordKind::Subject),
            SubjectId::parse("payments").unwrap(),
            "payments",
            "billing subject",
            "dev",
            SubjectStatus::Hotfixed,
            RoleId::parse("implementer").unwrap(),
        );
        s.hotfix = Some(HotfixInfo {
            prior_status: SubjectStatus::Shipped,
            change_id: Some(ChangeId::parse("hotfix-rounding").unwrap()),
            pir_due_at: DateTime::parse_from_rfc3339("2026-08-01T12:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
            reason: "emergency rounding fix in prod".to_string(),
            actor: Actor::new_unattributed("oncall"),
        });
        s
    });
}
