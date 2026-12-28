//! The lint rules: which rule says what at which level, and which record it may judge.
//!
//! A record that is false or does not read, and a writer without the right, always block. A lint rule judges the rest: a
//! true record whose process or shape falls short. The policy gives each rule a level and options in one section
//! ([`resolve`]); the table of the rules and their defaults is [`rules`].
//!
//! # Earlier records
//! Every record is judged by what was approved when it was written ([`history`]) and never more strictly than the policy
//! says now. So a rule that is turned on or tightened reaches the records written after its approval, and one that is
//! loosened is loose at once. A violation without a rule ([`crate::Violation::rule`]) is not lint, and no level reaches it.
//!
//! # Who judges
//! [`LintPolicy::judge`] is the one judgement. A check hands it a rule, the time of the record it asks about, and whether
//! given settings are broken; the answer says at which level the rule is broken. Advisory mode is not known here: the caller
//! turns `error` into `warn` as its last step.

pub mod history;
pub mod old_keys;
pub mod options;
pub mod resolve;
pub mod rules;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub use canon_model::files::lint::{Level, LintSection};
use canon_model::RecordKind;
use chrono::{DateTime, Utc};
use serde_yaml::Value;

pub use history::{check_history, next_history, Before, History, NextHistory, Since};
pub use old_keys::{moved, Moved, OldKeyProblem, OLD_KEYS};
pub use options::{Options, Scope};
pub use resolve::{LintProblem, Setting, Settings};
pub use rules::{RuleId, RuleSpec, FIXED_BRIEF_RULES, RULES};

use crate::policy::PolicyField;
use options::Predicates;
use resolve::{Document, Kind};

/// When what a rule judges was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// It is being written by this command: the policy in force judges it, approved or not.
    Now,
    /// The record of this time: what was approved then judges it.
    Record(DateTime<Utc>),
}

/// What a rule says of one record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The policy in force finds nothing, or does not ask.
    Clear,
    /// The policy in force finds it broken, and the one the record was written under did not ask for it.
    Spared,
    /// Broken, at this level: the lower one of now and of when the record was written.
    Broken(Level),
}

/// The lint rules of a policy, now and as each approval left them.
#[derive(Debug, Clone)]
pub struct LintPolicy {
    now: Settings,
    history: History,
    /// The rules no approval ever changed ([`History::unchanged`]).
    unchanged: BTreeSet<RuleId>,
    written: BTreeSet<RuleId>,
    /// Whether the document has the section, and not the keys it replaces.
    is_section: bool,
    problems: Vec<LintProblem>,
}

impl Default for LintPolicy {
    /// Without a policy: every rule at its default, for every record.
    fn default() -> Self {
        Self {
            now: Settings::default(),
            history: History::none(),
            unchanged: RULES.iter().map(|spec| spec.id).collect(),
            written: BTreeSet::new(),
            is_section: false,
            problems: Vec::new(),
        }
    }
}

impl LintPolicy {
    /// The rules of the policy document `value` under `repo`, whose approval says what held before. An entry that is wrong is
    /// a problem and leaves its rule at the default.
    pub(crate) fn of(
        repo: &Path,
        value: &Value,
        risk_routing: BTreeMap<String, PolicyField<bool>>,
        predicates: &Predicates<'_>,
    ) -> Self {
        let mut problems = Vec::new();
        let routing = risk_routing.clone();
        let Some(Document { stated, kind }) =
            Document::of(value, risk_routing, predicates, &mut problems)
        else {
            // The check of the old key that does not read fails the gate; nothing is guessed here.
            let now = Settings {
                risk_routing: routing,
                ..Settings::default()
            };
            return Self {
                history: History::from_the_beginning(now.clone()),
                now,
                ..Self::default()
            };
        };
        let history = match kind {
            // Until the closing step of the migration an old key is read as the rule it became, always in force.
            Kind::OldKeys { rounds_since } => {
                History::of_old_keys(stated.settings.clone(), rounds_since)
            }
            Kind::Section => History::in_force(repo, &stated, true, predicates),
            Kind::Neither => History::in_force(repo, &stated, false, predicates),
        };
        Self {
            unchanged: history.unchanged(&stated.settings),
            now: stated.settings,
            history,
            written: stated.written,
            is_section: kind == Kind::Section,
            problems,
        }
    }

    /// Whether the policy has a `lint` section.
    pub const fn is_section(&self) -> bool {
        self.is_section
    }

    /// Whether the policy writes `rule`, at `off` included.
    pub fn is_written(&self, rule: RuleId) -> bool {
        self.written.contains(&rule)
    }

    /// What the policy in force says of `rule`.
    pub fn now(&self, rule: RuleId) -> &Setting {
        self.now.rule(rule)
    }

    /// The settings that judge what was written at `at`, before the ones in force now soften them.
    pub fn settings_at(&self, at: At) -> &Settings {
        match at {
            At::Now => &self.now,
            At::Record(at) => self.history.at(at),
        }
    }

    /// Since when `rule` is as it is now.
    pub fn since(&self, rule: RuleId) -> Since {
        self.history.since(rule, self.now(rule))
    }

    /// Since when `holds` has been true of what the policy asks, up to now. A rule that keeps a limit asks with it when that
    /// limit began, which a change of its level does not move.
    pub fn since_when(&self, holds: impl Fn(&Settings) -> bool) -> Since {
        self.history.since_when(holds)
    }

    /// Whether every record is judged by what the policy says of `rule` now, whenever it was written.
    pub(crate) fn asks_every_record_alike(&self, rule: RuleId) -> bool {
        rule.spec().since.is_none() && self.unchanged.contains(&rule)
    }

    /// The rules below their default, each with its level, in the order of [`RULES`].
    pub fn lowered(&self) -> Vec<(RuleId, Level)> {
        RULES
            .iter()
            .map(|spec| (spec, self.now(spec.id).level))
            .filter(|(spec, level)| *level < spec.default)
            .map(|(spec, level)| (spec.id, level))
            .collect()
    }

    /// Whether the policy writes a rule that judges the spec corpus as a whole.
    pub fn judges_corpus(&self) -> bool {
        self.written.iter().any(|rule| rule.spec().judges_corpus)
    }

    /// Whether a record of `kind` that does not read blocks because the policy writes a rule that reads it. `off` counts:
    /// a broken record is never lint, and lowering a rule must not hide one.
    pub fn blocks_unread(&self, kind: RecordKind) -> bool {
        self.written
            .iter()
            .any(|rule| rule.spec().reads.contains(&kind))
    }

    /// The entries of the section that are wrong. With one there, the level of a rule cannot be told.
    pub fn problems(&self) -> &[LintProblem] {
        &self.problems
    }

    /// What `rule` says of what was written at `at`. `breaks` says whether it is broken under given settings; it is asked
    /// about those of then and those of now, and never what the caller cannot tell: a record that does not read is a
    /// violation without a rule, made before this is called.
    pub fn judge(&self, rule: RuleId, at: At, breaks: impl Fn(&Settings) -> bool) -> Outcome {
        self.judge_row(rule.spec(), at, breaks)
    }

    fn judge_row(&self, row: &RuleSpec, at: At, breaks: impl Fn(&Settings) -> bool) -> Outcome {
        let level = self.now(row.id).level;
        if level == Level::Off || !breaks(&self.now) {
            return Outcome::Clear;
        }
        let At::Record(time) = at else {
            return Outcome::Broken(level);
        };
        if row.since_time().is_some_and(|since| time < since) {
            return Outcome::Spared;
        }
        let then = self.settings_at(at);
        let before = then.rule(row.id).level;
        if before == Level::Off || !breaks(then) {
            Outcome::Spared
        } else {
            Outcome::Broken(level.min(before))
        }
    }
}

/// What is wrong with the `lint` section of the policy `text`; empty without one, and for a text that is no YAML.
pub fn problems_in(text: &str) -> Vec<LintProblem> {
    if !text.contains("lint") {
        return Vec::new();
    }
    Document::read(text, &Predicates::on_demand())
        .err()
        .unwrap_or_default()
}

#[cfg(test)]
use resolve::Stated;

#[cfg(test)]
impl LintPolicy {
    /// The policy whose `lint` section is `section` and was always in force.
    pub(crate) fn always(section: &str) -> Self {
        let document = Document::read(&format!("lint: {section}"), &Predicates::on_demand())
            .unwrap()
            .unwrap();
        let Stated { settings, written } = document.stated;
        let history = History::from_the_beginning(settings.clone());
        Self {
            unchanged: history.unchanged(&settings),
            now: settings,
            history,
            written,
            is_section: true,
            problems: Vec::new(),
        }
    }

    /// The same beside `routing`, always in force too.
    pub(crate) fn with_risk_routing(self, routing: &BTreeMap<String, PolicyField<bool>>) -> Self {
        let now = Settings {
            risk_routing: routing.clone(),
            ..self.now
        };
        Self {
            history: History::from_the_beginning(now.clone()),
            now,
            ..self
        }
    }
}

#[cfg(test)]
mod tests;
