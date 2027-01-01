//! The one table of the lint rules: their names, their defaults and what each one reads.

use canon_model::RecordKind;
use canon_model::files::lint::Level;
use chrono::{DateTime, Utc};

/// The name of a rule of [`RULES`]. Only the table makes one, so a rule that is not in it cannot be asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuleId(&'static str);

impl RuleId {
    pub const REVIEW_ROUNDS: Self = Self("review-rounds");
    pub const REVIEW_MISSING: Self = Self("review-missing");
    pub const OPEN_BLOCKER: Self = Self("open-blocker");
    pub const BLOCKER_UNVERIFIED: Self = Self("blocker-unverified");
    pub const EVIDENCE_MISSING: Self = Self("evidence-missing");
    pub const EVIDENCE_DIVERGENT: Self = Self("evidence-divergent");
    pub const EVIDENCE_STEPS: Self = Self("evidence-steps");
    pub const EVIDENCE_REVERIFY: Self = Self("evidence-reverify");
    pub const EVIDENCE_ROLE: Self = Self("evidence-role");
    pub const EVIDENCE_STALE: Self = Self("evidence-stale");
    pub const CI_RUN_STALE: Self = Self("ci-run-stale");
    pub const SURFACE_REVIEW_STALE: Self = Self("surface-review-stale");
    pub const TEST_MISSING: Self = Self("test-missing");
    pub const PROOF_LEVEL: Self = Self("proof-level");
    pub const EVIDENCE_BINDING: Self = Self("evidence-binding");
    pub const CI_RUN: Self = Self("ci-run");
    pub const AUDIT_MISSING: Self = Self("audit-missing");
    pub const CASE_MISSING: Self = Self("case-missing");
    pub const SCENARIO_UNOWNED: Self = Self("scenario-unowned");
    pub const REFERENCE_DANGLING: Self = Self("reference-dangling");
    pub const WORKFLOW_SCALE: Self = Self("workflow-scale");
    pub const WORKFLOW_STEP: Self = Self("workflow-step");
    pub const WORKFLOW_TRIGGER: Self = Self("workflow-trigger");
    pub const TASK_EVIDENCE: Self = Self("task-evidence");
    pub const BRIEF_UNAPPROVED: Self = Self("brief-unapproved");

    /// The rule of that name, if there is one.
    pub fn parse(name: &str) -> Option<Self> {
        RULES
            .iter()
            .map(|spec| spec.id)
            .find(|rule| rule.as_str() == name)
    }

    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// The row of the rule.
    pub fn spec(self) -> &'static RuleSpec {
        RULES
            .iter()
            .find(|spec| spec.id == self)
            .expect("a RuleId names a row of RULES")
    }
}

impl std::fmt::Display for RuleId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

/// One row of [`RULES`].
#[derive(Debug, Clone, Copy)]
pub struct RuleSpec {
    pub id: RuleId,
    /// The level of a rule the policy does not write.
    pub default: Level,
    /// The records whose breaking would hide a violation of the rule: a policy that writes the rule, `off` included, blocks
    /// on them ([`super::LintPolicy::blocks_unread`]).
    pub reads: &'static [RecordKind],
    /// Whether writing the rule makes the gate judge the spec corpus as a whole ([`super::LintPolicy::judges_corpus`]).
    pub judges_corpus: bool,
    /// The day (`YYYY-MM-DD`) of the release that added the rule, which judges no record written before it. `None` for the
    /// rules of the first release.
    pub since: Option<&'static str>,
}

impl RuleSpec {
    /// [`Self::since`] as a time.
    pub fn since_time(&self) -> Option<DateTime<Utc>> {
        self.since
            .map(|day| canon_model::timestamp::parse(day).expect("RULES dates a rule YYYY-MM-DD"))
    }
}

const fn rule(id: RuleId, default: Level) -> RuleSpec {
    RuleSpec {
        id,
        default,
        reads: &[],
        judges_corpus: false,
        since: None,
    }
}

const fn corpus_rule(id: RuleId, default: Level, reads: &'static [RecordKind]) -> RuleSpec {
    RuleSpec {
        id,
        default,
        reads,
        judges_corpus: true,
        since: None,
    }
}

const fn brief_rule(name: &'static str, default: Level) -> RuleSpec {
    rule(RuleId(name), default)
}

/// Every rule that takes a level: the process rules first, then those of a brief. Where two rules are equally strict on one
/// record, the earlier one names it.
pub const RULES: [RuleSpec; 59] = [
    RuleSpec {
        reads: &[RecordKind::Finding, RecordKind::Review],
        ..rule(RuleId::REVIEW_ROUNDS, Level::Off)
    },
    corpus_rule(RuleId::REVIEW_MISSING, Level::Off, &[]),
    corpus_rule(RuleId::OPEN_BLOCKER, Level::Off, &[RecordKind::Finding]),
    corpus_rule(
        RuleId::BLOCKER_UNVERIFIED,
        Level::Off,
        &[RecordKind::Finding],
    ),
    corpus_rule(RuleId::EVIDENCE_MISSING, Level::Error, &[]),
    corpus_rule(RuleId::EVIDENCE_DIVERGENT, Level::Error, &[]),
    RuleSpec {
        reads: &[RecordKind::Evidence],
        ..rule(RuleId::EVIDENCE_STEPS, Level::Error)
    },
    rule(RuleId::EVIDENCE_REVERIFY, Level::Error),
    rule(RuleId::EVIDENCE_ROLE, Level::Error),
    rule(RuleId::EVIDENCE_STALE, Level::Error),
    RuleSpec {
        reads: &[RecordKind::CiRun],
        since: Some("2026-12-29"),
        ..rule(RuleId::CI_RUN_STALE, Level::Warn)
    },
    RuleSpec {
        reads: &[RecordKind::Review],
        since: Some("2026-12-31"),
        ..rule(RuleId::SURFACE_REVIEW_STALE, Level::Warn)
    },
    rule(RuleId::TEST_MISSING, Level::Warn),
    corpus_rule(RuleId::PROOF_LEVEL, Level::Off, &[]),
    rule(RuleId::EVIDENCE_BINDING, Level::Off),
    corpus_rule(RuleId::CI_RUN, Level::Off, &[]),
    corpus_rule(RuleId::AUDIT_MISSING, Level::Off, &[]),
    corpus_rule(RuleId::CASE_MISSING, Level::Error, &[]),
    corpus_rule(RuleId::SCENARIO_UNOWNED, Level::Off, &[]),
    corpus_rule(RuleId::REFERENCE_DANGLING, Level::Off, &[]),
    rule(RuleId::WORKFLOW_SCALE, Level::Error),
    rule(RuleId::WORKFLOW_STEP, Level::Error),
    rule(RuleId::WORKFLOW_TRIGGER, Level::Error),
    rule(RuleId::TASK_EVIDENCE, Level::Error),
    rule(RuleId::BRIEF_UNAPPROVED, Level::Error),
    brief_rule("brief.section-missing", Level::Error),
    brief_rule("brief.section-order", Level::Error),
    brief_rule("brief.placeholder", Level::Error),
    brief_rule("brief.flow-no-steps", Level::Error),
    brief_rule("brief.detail-mismatch", Level::Error),
    brief_rule("brief.flow-uncovered", Level::Error),
    brief_rule("brief.flow-no-failure", Level::Error),
    brief_rule("brief.chore-section", Level::Error),
    brief_rule("brief.chore-category", Level::Error),
    brief_rule("brief.chore-empty", Level::Error),
    brief_rule("brief.fix-empty", Level::Error),
    brief_rule("brief.design-ref", Level::Error),
    brief_rule("brief.conditional-ref", Level::Error),
    brief_rule("brief.module-place", Level::Error),
    brief_rule("brief.imports", Level::Error),
    brief_rule("brief.stray-heading", Level::Error),
    brief_rule("brief.legacy", Level::Warn),
    RuleSpec {
        since: Some("2026-12-30"),
        ..brief_rule("brief.set-aside", Level::Warn)
    },
    brief_rule("prose.code-citation", Level::Error),
    brief_rule("prose.evaluative", Level::Warn),
    brief_rule("prose.connective", Level::Warn),
    brief_rule("prose.contrast", Level::Warn),
    brief_rule("prose.colloquial", Level::Warn),
    brief_rule("prose.degree", Level::Warn),
    brief_rule("prose.sentence-length", Level::Warn),
    brief_rule("prose.paragraph-length", Level::Warn),
    brief_rule("prose.key-sentence", Level::Warn),
    brief_rule("prose.parenthetical", Level::Warn),
    brief_rule("prose.decision-history", Level::Warn),
    brief_rule("prose.ai-vocabulary", Level::Warn),
    brief_rule("prose.ko-ending", Level::Warn),
    brief_rule("prose.ja-ending", Level::Warn),
    brief_rule("prose.ja-wording", Level::Warn),
    brief_rule("prose.length", Level::Warn),
];

/// The rules of a brief that say a record is false or a writer has no right. They take no level: a policy that sets one is
/// wrong.
pub const FIXED_BRIEF_RULES: [&str; 11] = [
    "brief.section-duplicate",
    "brief.flow-duplicate-id",
    "brief.waiver-invalid",
    "brief.frontmatter-invalid",
    "brief.old-format",
    "brief.replaced-decision",
    "brief.design-path",
    "brief.unattributed",
    "brief.no-kind",
    "brief.touches-missing",
    "brief.pins-changed",
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_rule_has_one_row_a_readable_date_and_no_fixed_name() {
        let names: BTreeSet<&str> = RULES.iter().map(|spec| spec.id.as_str()).collect();
        assert_eq!(names.len(), RULES.len());
        assert!(FIXED_BRIEF_RULES.iter().all(|name| !names.contains(name)));
        for spec in &RULES {
            assert_eq!(RuleId::parse(spec.id.as_str()), Some(spec.id));
            assert_eq!(spec.since_time().is_some(), spec.since.is_some());
        }
    }
}
