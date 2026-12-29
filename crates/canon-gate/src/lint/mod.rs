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
use sha2::{Digest as _, Sha256};

use history::Approval;
pub use history::{check_history, next_history, Before, History, NextHistory, Since};
pub use old_keys::{moved, Moved, OldKeyProblem, OLD_KEYS};
pub use options::{Options, Scope};
pub use resolve::{LintProblem, Setting, Settings};
pub use rules::{RuleId, RuleSpec, FIXED_BRIEF_RULES, RULES};

use crate::policy::PolicyField;
use options::Predicates;
use resolve::{stated, Document};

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
    /// Whether the document has the section, and none of the keys it replaces.
    is_section: bool,
    /// Whether a key the section replaces is left, so that no level of a rule can be told.
    old_keys: bool,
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
            old_keys: false,
            problems: Vec::new(),
        }
    }
}

impl LintPolicy {
    /// The rules of the policy document `value` under `repo`, whose text has `digest` (`None` without a text) and whose
    /// approval says what held before. An entry that is wrong is a problem and leaves its rule at the default.
    ///
    /// What judges is what a person approved: a text that changed since its approval, or is gone, asks nothing new and
    /// lifts nothing, and one that nobody approved asks no rule for less than its default.
    pub(crate) fn of(
        repo: &Path,
        value: &Value,
        digest: Option<&str>,
        risk_routing: BTreeMap<String, PolicyField<bool>>,
        predicates: &Predicates<'_>,
    ) -> Self {
        if let Some(left) = old_keys::left(value) {
            let now = Settings {
                risk_routing,
                ..Settings::default()
            };
            return Self {
                history: History::from_the_beginning(now.clone()),
                now,
                old_keys: true,
                problems: vec![left],
                ..Self::default()
            };
        }
        let mut problems = Vec::new();
        let is_section = value.get("lint").is_some();
        let section = value.get("lint").map_or_else(LintSection::default, |lint| {
            resolve::section(lint, &mut problems)
        });
        let mut stated = stated(&section, risk_routing, predicates, &mut problems);
        let approval = Approval::under(repo);
        let history = History::in_force(&approval, &stated, is_section, predicates);
        match &approval {
            Approval::Never if is_section => stated.settings.raise_to_defaults(),
            Approval::Read(approval) if digest != Some(approval.policy_digest.as_str()) => {
                let approved = history.last_approved(approval, &stated.settings);
                stated.written.extend(approved.not_at_default());
                stated.settings = approved;
            }
            _ => {}
        }
        Self {
            unchanged: history.unchanged(&stated.settings),
            now: stated.settings,
            history,
            written: stated.written,
            is_section,
            old_keys: false,
            problems,
        }
    }

    /// Whether the policy has a `lint` section.
    pub const fn is_section(&self) -> bool {
        self.is_section
    }

    /// Whether a key the section replaces is left. No level can be told then: every rule here is at its default.
    pub const fn has_old_keys(&self) -> bool {
        self.old_keys
    }

    /// Whether the same evidence can be stale later with no record and no commit in between: a predicate of
    /// `evidence-stale` reads the time, as the policy asks now or as an approval left it, which still judges the records
    /// written since.
    pub fn staleness_reads_the_time(&self) -> bool {
        std::iter::once(&self.now)
            .chain(self.history.approved())
            .any(|settings| {
                matches!(
                    &settings.rule(RuleId::EVIDENCE_STALE).options,
                    Options::Stale { max_commits_behind, surface_scoped }
                        if max_commits_behind.reads_the_time() || surface_scoped.reads_the_time()
                )
            })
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

    /// The entries of the section that are wrong, or the old keys that are left. With one there, the level of a rule cannot
    /// be told.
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

/// `sha256:<hex>` over the bytes of a policy, as its approval records it.
pub fn policy_digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

/// What is wrong with the lint rules of the policy `text`: an entry of `lint`, or an old key that is left. Empty for a text
/// that is no YAML.
pub fn problems_in(text: &str) -> Vec<LintProblem> {
    if !["lint"]
        .iter()
        .chain(&OLD_KEYS)
        .any(|key| text.contains(key))
    {
        return Vec::new();
    }
    if let Some(left) = serde_yaml::from_str(text)
        .ok()
        .and_then(|policy| old_keys::left(&policy))
    {
        return vec![left];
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
            old_keys: false,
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
