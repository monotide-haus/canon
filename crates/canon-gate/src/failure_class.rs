//! Stable failure-class strings (design decision 9, D9): the SAME
//! eleven strings every wave-2 check (coverage/D3a, verdict-ledger/D3b,
//! staleness, trust-ladder promotion, the flag ratchet,
//! `gated-task-completion`'s checkbox-flip guard,
//! `spec_coverage.require_review`'s open-blocker rule, and the audit
//! check's false-success rule) emits, grep-stable
//! like `tools/parity.py::FAILURE_CLASSES`
//! (the donor parity-harness audit's static-gate notes §3.1) —
//! never renamed without migrating every fixture + hook in the same
//! change (design decision 9's own text).
//!
//! [`FAILURE_CLASSES`] is the primary, wire-format artifact (a plain
//! `&'static str` list, matching parity.py's own choice of a string
//! tuple over an `Enum` "so shell/other-language consumers ... can
//! match by substring without a shared type" — static-gate.md §3.1);
//! [`FailureClass`] is the typed Rust enum this crate's own violation
//! sites construct from, GENERATING [`FAILURE_CLASSES`] so the two can
//! never silently drift (mirrors `canon_model::FailureClass`'s own
//! `as_str`/`from_str_exact` shape, `canon-model/src/evidence.rs` — a
//! DIFFERENT closed vocabulary for a different gate layer: S1's five
//! classes cover evidence-INTEGRITY malformed-input; this crate's
//! ten cover the trust-SPINE gate's own violations. `malformed` (S1)
//! and `malformed-evidence` (here) are deliberately distinct strings
//! for exactly that reason.).

use canon_model::files::lint::Level;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::lint::RuleId;

/// The trust-spine gate's ten closed failure classes (design
/// decision 9). Renaming a variant's [`FailureClass::as_str`] value is
/// a coordinated migration (fixtures + hooks in the same change) —
/// never a silent rename.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum FailureClass {
    /// A policy-derived required cell has no evidence record at all
    /// (D3a, `specs/trust-spine-gate/spec.md` "Required cell with no
    /// evidence fails coverage"). S5 wave-2's static coverage check
    /// (task 1.2) emits this.
    UncoveredCell,
    /// An artifact's `reviewed` lifecycle tag has no matching ledger
    /// review-record (D21, spec.md "reviewed without a review-record
    /// is a violation"). [`crate::trust_ladder::TrustRung::classify`]
    /// already produces the `UnreviewedPromotion` rung this class
    /// names; S5 wave-2's trust-ladder check (task 1.4/1.9) emits the
    /// violation. `spec_coverage.require_review` (issue #2) emits it
    /// too, for a scenario whose subject is claimed done without a
    /// qualifying review; the detail says which rule failed.
    UnreviewedPromotion,
    /// An artifact's achieved trust level is below `policy.yaml`'s
    /// `trust_required` for its class, scoped to a release check only
    /// (D7, spec.md "Severity below the required trust level at
    /// release"). Never fires outside that release profile.
    TrustBelowRequired,
    /// A passing evidence record has degraded to stale — its surface
    /// changed since the record was produced, or HEAD is beyond the
    /// `max_commits_behind` ceiling (D3b/A3, spec.md "Staleness
    /// detection"). [`crate::policy::PolicyResolution::staleness`]'s
    /// schema is ready; S5 wave-2's staleness check (task 1.7) reads
    /// it.
    StaleEvidence,
    /// A candidate evidence record does not parse / is missing a
    /// required field (§7 "malformed evidence is no evidence") — this
    /// crate's trust-spine-scoped analog of
    /// `canon_model::FailureClass::Malformed`; deliberately a
    /// DIFFERENT wire string (module doc).
    MalformedEvidence,
    /// An artifact carries the human-only `flagged` overlay — never
    /// green regardless of any passing evidence (D21, spec.md "flagged
    /// overrides passing evidence").
    /// [`crate::trust_ladder::TrustRung::Flagged`] is the rung this
    /// class names.
    Flagged,
    /// `canon tasks done <n> --parent <change>` flipped (or was asked to flip) a
    /// checkbox with no matching `EvidenceRecord`
    /// (`gated-task-completion` capability, design decision 6). S5
    /// wave-2's checkbox-grammar surface (task 3.2/3.4) emits this.
    UnevidencedFlip,
    /// Fabrication-marker scanning found a blocklisted marker token or a
    /// bare `verified` claim with no attached structured result
    /// (`gated-task-completion` capability, design decision 6,
    /// `scanFakeMarkers` shape). S5 wave-2's fabrication scanner (task
    /// 3.3/3.4) emits this.
    FabricatedEvidence,
    /// An open `blocker` [`canon_model::Finding`] (latest version per
    /// `(change_id, round, seq)`) sits on a change adopted by a subject
    /// `spec_coverage.require_review` puts in scope (issue #2), joined
    /// from both sides: the subject's `change_ids` or the change's
    /// `subject_ids` (0.18 D4). Silent unless that policy is present with
    /// `block_on_findings`.
    OpenBlocker,
    /// A scenario's latest AUDIT record (`canon evidence add --kind
    /// audit`, 0.15 D3) is `refuted`: an external evaluator found its
    /// declared success false. A declared `faithful` verdict does not
    /// override it — only a newer audit does. Always on: a refuted
    /// audit is a recorded fact, whether or not
    /// `spec_coverage.require_audit` sampled the scenario.
    FalseSuccess,
    /// A record file named by the 0.29 rule (an `area=` level, a 12-hex
    /// digest, `kind=evidence_record/`) sits in the ledger. Canon 0.30
    /// never uses it for a verdict; `canon migrate` renames it (0.30
    /// `ledger-naming`). Always on, whatever the policy.
    OldLayout,
    /// A committed record's JCS `digest` does not match its recomputed
    /// RFC 8785 digest (0.58a F1, `canon-gate/record-digest-mismatch`).
    RecordDigestMismatch,
    /// A committed record failed strict generation-dispatch validation
    /// (`UNKNOWN_GENERATION`, `HYBRID_FIELDS`, `DIGEST_MISSING`,
    /// `QUOTE_MISSING`, invalid `authority` or `activity`; 0.58a F1).
    RecordMalformed,
    /// A change's `change_state` `supersedes` chain has two heads, a missing target,
    /// or a cycle (0.58b F4, `change-state-fork`).
    ChangeStateFork,
    /// A stored DSSE approval envelope is structurally corrupt or carries the wrong
    /// `payloadType` (0.58b F5, `approval-envelope-malformed`).
    ApprovalEnvelopeMalformed,
    /// A stored DSSE approval envelope fails Ed25519 signature, signer, key, meaning,
    /// or operation-binding verification (0.58b F5, `approval-signature-invalid`).
    ApprovalSignatureInvalid,
    /// Two or more distinct findings (different `Finding::identity_key()`) share the
    /// same `(change_id, round, seq)` id in the active ledger (`finding-id-conflict`).
    FindingIdConflict,
    /// An open change holds a review round past the policy's `reviews.max_rounds` in one stage (plan, code) that no
    /// escalated record at that round or later covers, or the `reviews:` section is malformed (0.61, `review-round-cap`).
    ReviewRoundCap,
}

impl FailureClass {
    /// All eighteen classes, in [`FAILURE_CLASSES`]'s own order — the one
    /// iteration point [`FAILURE_CLASSES`] and
    /// [`FailureClass::from_str_exact`] both walk.
    pub const ALL: [FailureClass; 18] = [
        FailureClass::UncoveredCell,
        FailureClass::UnreviewedPromotion,
        FailureClass::TrustBelowRequired,
        FailureClass::StaleEvidence,
        FailureClass::MalformedEvidence,
        FailureClass::Flagged,
        FailureClass::UnevidencedFlip,
        FailureClass::FabricatedEvidence,
        FailureClass::OpenBlocker,
        FailureClass::FalseSuccess,
        FailureClass::OldLayout,
        FailureClass::RecordDigestMismatch,
        FailureClass::RecordMalformed,
        FailureClass::ChangeStateFork,
        FailureClass::ApprovalEnvelopeMalformed,
        FailureClass::ApprovalSignatureInvalid,
        FailureClass::FindingIdConflict,
        FailureClass::ReviewRoundCap,
    ];

    /// The stable, grep-able wire string. Matches
    /// `#[serde(rename_all = "kebab-case")]` exactly — asserted by a
    /// test below, so the two representations can never silently
    /// diverge.
    pub fn as_str(self) -> &'static str {
        match self {
            FailureClass::UncoveredCell => "uncovered-cell",
            FailureClass::UnreviewedPromotion => "unreviewed-promotion",
            FailureClass::TrustBelowRequired => "trust-below-required",
            FailureClass::StaleEvidence => "stale-evidence",
            FailureClass::MalformedEvidence => "malformed-evidence",
            FailureClass::Flagged => "flagged",
            FailureClass::UnevidencedFlip => "unevidenced-flip",
            FailureClass::FabricatedEvidence => "fabricated-evidence",
            FailureClass::OpenBlocker => "open-blocker",
            FailureClass::FalseSuccess => "false-success",
            FailureClass::OldLayout => "old-layout",
            FailureClass::RecordDigestMismatch => "record-digest-mismatch",
            FailureClass::RecordMalformed => "record-malformed",
            FailureClass::ChangeStateFork => "change-state-fork",
            FailureClass::ApprovalEnvelopeMalformed => "approval-envelope-malformed",
            FailureClass::ApprovalSignatureInvalid => "approval-signature-invalid",
            FailureClass::FindingIdConflict => "finding-id-conflict",
            FailureClass::ReviewRoundCap => "review-round-cap",
        }
    }

    /// Parse a failure-class wire string back to its variant — used by
    /// the fixture corpus's `expected_failures.txt` reader (S5
    /// wave-2, task 5.2), never by production violation-raising code.
    pub fn from_str_exact(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == s)
    }
}

/// The grep-stable wire-format string list (module doc) — generated
/// FROM [`FailureClass::ALL`] so the two representations can never
/// silently diverge (asserted by a test below). This, not the typed
/// enum, is what a shell hook or a fixture's `expected_failures.txt`
/// greps against (static-gate.md §3.1's rationale for a plain string
/// list over an `Enum`).
pub const FAILURE_CLASSES: [&str; 18] = [
    "uncovered-cell",
    "unreviewed-promotion",
    "trust-below-required",
    "stale-evidence",
    "malformed-evidence",
    "flagged",
    "unevidenced-flip",
    "fabricated-evidence",
    "open-blocker",
    "false-success",
    "old-layout",
    "record-digest-mismatch",
    "record-malformed",
    "change-state-fork",
    "approval-envelope-malformed",
    "approval-signature-invalid",
    "finding-id-conflict",
    "review-round-cap",
];
/// subject, detail)` + its `.line()` wire-format renderer exactly
/// (static-gate.md §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Violation {
    pub class: FailureClass,
    pub subject: String,
    pub detail: String,
    /// The name of the reason of the violation, for a class that has several (`live_proof_missing`, `proof_tag_invalid`); `None` for the rest.
    /// A reader groups on it and never reads it back out of `detail`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Whether the violation says that a process step is missing from a true record: the only kind advisory mode (0.62)
    /// turns into a warning. `false` unless the site that found it says so with [`Violation::process`], so a new check
    /// blocks until someone decides otherwise.
    #[serde(skip)]
    process: bool,
    /// The lint rule the violation is of and the level it was found at. A violation without one is fixed: no level reaches it.
    #[serde(skip)]
    lint: Option<(RuleId, Level)>,
    /// The step the violation asks for, where the check can name it (0.68).
    #[serde(skip)]
    step: Option<Box<Step>>,
}

/// Boxed in a [`Violation`], which many functions return as their error.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Step {
    command: String,
    role: Option<String>,
}

impl Violation {
    pub fn new(class: FailureClass, subject: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            class,
            subject: subject.into(),
            detail: detail.into(),
            reason: None,
            process: false,
            lint: None,
            step: None,
        }
    }

    /// The violation with the one command that takes its step, a value only the caller knows as a `<placeholder>`. Without one
    /// `detail` says what to do instead. `canon status` names it as the next step.
    pub fn with_command(self, command: impl Into<String>) -> Self {
        self.with_step(command, None)
    }

    /// [`Self::with_command`], and the role of canon that takes the step where the check knows it.
    pub fn with_step(mut self, command: impl Into<String>, role: Option<String>) -> Self {
        self.step = Some(Box::new(Step {
            command: command.into(),
            role,
        }));
        self
    }

    /// The command [`Self::with_command`] gave.
    pub fn command(&self) -> Option<&str> {
        self.step.as_ref().map(|step| step.command.as_str())
    }

    /// The role [`Self::with_step`] gave.
    pub fn role(&self) -> Option<&str> {
        self.step.as_ref()?.role.as_deref()
    }

    /// The violation with its reason named.
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    /// The violation marked as a missing process step. Never for a record that is false or unreadable (integrity), nor
    /// for one whose writer had no right to it (authority).
    pub fn process(mut self) -> Self {
        self.process = true;
        self
    }

    /// Whether advisory mode may turn the violation into a warning.
    pub fn is_process(&self) -> bool {
        self.process || self.lint.is_some()
    }

    /// The violation as one of the lint rule `rule`, broken at `level`: a true record whose process or shape falls short.
    pub fn lint(mut self, rule: RuleId, level: Level) -> Self {
        self.lint = Some((rule, level));
        self
    }

    /// The lint rule; `None` for a violation no level reaches.
    pub fn rule(&self) -> Option<RuleId> {
        self.lint.map(|(rule, _)| rule)
    }

    /// The level the rule was broken at.
    pub fn level(&self) -> Option<Level> {
        self.lint.map(|(_, level)| level)
    }

    /// Whether the violation fails the gate and refuses a write: a fixed one, and one of a rule at `error`.
    pub fn blocks(&self) -> bool {
        self.level().is_none_or(Level::blocks)
    }

    /// The violation as advisory mode says it: at `warn` where its rule was broken at `error`.
    #[must_use]
    pub fn lowered(mut self) -> Self {
        if let Some((_, level)) = &mut self.lint {
            *level = (*level).min(Level::Warn);
        }
        self
    }

    /// The grep-stable wire line: `"{class} {subject} — {detail}"`
    /// (parity.py `Violation.line()`, static-gate.md §3.1) — the same
    /// format a fixture's `expected_failures.txt` (S5 wave-2, task
    /// 5.1) is meant to diff against.
    pub fn line(&self) -> String {
        format!("{} {} — {}", self.class.as_str(), self.subject, self.detail)
    }

    /// The `(class, subject)` pair `cmd_selftest`'s exact-set-match
    /// oracle diffs on (fixtures-selftest audit pattern 3.2) — S5
    /// wave-2's `canon selftest --suite trust-spine-gate` (task 5.2) reduces every actual
    /// violation to this shape before comparing against `EXPECTED`.
    pub fn pair(&self) -> (FailureClass, String) {
        (self.class, self.subject.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// gate.advisory.08: a check that does not say otherwise blocks, whatever its class.
    #[test]
    fn gate_advisory_08_a_new_violation_of_every_class_is_not_process() {
        for class in FailureClass::ALL {
            let violation = Violation::new(class, "s", "d").with_reason("r");
            assert!(!violation.is_process(), "{}", class.as_str());
            assert!(violation.process().is_process());
        }
    }

    /// `FAILURE_CLASSES` stability test (acceptance criterion): the
    /// eleven wire strings are exactly [`FailureClass::ALL`]'s
    /// `as_str()` output, in the same order, and every string
    /// round-trips through [`FailureClass::from_str_exact`] — the two
    /// representations (grep-stable const, typed enum) can never
    /// silently diverge.
    #[test]
    fn failure_classes_const_matches_enum_exactly() {
        let from_enum: Vec<&str> = FailureClass::ALL.iter().map(|c| c.as_str()).collect();
        assert_eq!(from_enum, FAILURE_CLASSES.to_vec());
        for &s in &FAILURE_CLASSES {
            assert_eq!(
                FailureClass::from_str_exact(s).map(FailureClass::as_str),
                Some(s)
            );
        }
        assert_eq!(FailureClass::from_str_exact("not-a-real-class"), None);
    }

    /// Every variant's serde wire form (kebab-case) matches
    /// `as_str()` byte-for-byte — the invariant `FailureClass`'s doc
    /// comment claims.
    #[test]
    fn serde_wire_form_matches_as_str() {
        for class in FailureClass::ALL {
            let json = serde_json::to_string(&class).expect("serialize");
            assert_eq!(json, format!("\"{}\"", class.as_str()));
        }
    }

    #[test]
    fn violation_line_matches_parity_wire_format() {
        let v = Violation::new(
            FailureClass::UncoveredCell,
            "world.place-lock.02",
            "no evidence record for this cell",
        );
        assert_eq!(
            v.line(),
            "uncovered-cell world.place-lock.02 — no evidence record for this cell"
        );
        assert_eq!(
            v.pair(),
            (
                FailureClass::UncoveredCell,
                "world.place-lock.02".to_string()
            )
        );
    }

    #[test]
    fn all_has_exactly_eighteen_classes_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for class in FailureClass::ALL {
            assert!(
                seen.insert(class.as_str()),
                "duplicate failure class: {}",
                class.as_str()
            );
        }
        assert_eq!(seen.len(), 18);
    }
}
