//! Reading a `lint` section: the setting of every rule, and what is wrong with each entry.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::files::lint::{Level, LintSection};
use chrono::{DateTime, Utc};
use serde_yaml::{Mapping, Value};

use super::old_keys::{Moved, moved_with};
use super::options::{Options, Predicates, ROUTED, field, field_json, shown, slugs, wrong};
use super::rules::{FIXED_BRIEF_RULES, RULES, RuleId};
use crate::policy::PolicyField;

/// One entry of a `lint` section that is wrong. The policy is wrong with it: the gate fails, at no level, and no approval
/// takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintProblem {
    /// The entry as a path: `lint.rules.evidence-stale.options.max_commits_behind`. The old keys that are left are one entry.
    pub entry: String,
    /// What is wrong with it and what is allowed there.
    pub detail: String,
}

impl LintProblem {
    /// Whether old keys are left, which `canon migrate` moves, and not an entry somebody has to correct.
    pub fn is_old_key(&self) -> bool {
        !self.entry.starts_with("lint")
    }
}

impl std::fmt::Display for LintProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "`{}`: {}", self.entry, self.detail)
    }
}

/// The level of one rule and what it asks.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub level: Level,
    pub options: Options,
}

impl Setting {
    /// The setting of a rule the policy does not write.
    pub fn default_of(rule: RuleId) -> Self {
        Self {
            level: rule.spec().default,
            options: Options::default_of(rule),
        }
    }
}

/// Everything a lint rule is judged by: the setting of every rule, and the two keys several rules share.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Every rule of [`RULES`].
    pub(crate) rules: BTreeMap<RuleId, Setting>,
    pub(crate) exclude_lanes: Vec<String>,
    pub(crate) risk_routing: BTreeMap<String, PolicyField<bool>>,
}

impl Default for Settings {
    /// What holds without a policy.
    fn default() -> Self {
        Self {
            rules: RULES
                .iter()
                .map(|spec| (spec.id, Setting::default_of(spec.id)))
                .collect(),
            exclude_lanes: Vec::new(),
            risk_routing: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn rule(&self, rule: RuleId) -> &Setting {
        &self.rules[&rule]
    }

    /// Puts every rule that is below its default at its default.
    pub(crate) fn raise_to_defaults(&mut self) {
        for (rule, setting) in &mut self.rules {
            setting.level = setting.level.max(rule.spec().default);
        }
    }

    /// The rules these settings ask otherwise than no policy does.
    pub(crate) fn not_at_default(&self) -> impl Iterator<Item = RuleId> + '_ {
        self.rules
            .iter()
            .filter(|(rule, setting)| **setting != Setting::default_of(**rule))
            .map(|(rule, _)| *rule)
    }

    /// The scenario lanes the rules about scenarios leave out (`lint.exclude_lanes`).
    pub fn exclude_lanes(&self) -> &[String] {
        &self.exclude_lanes
    }

    /// The policy's `risk_routing`, which `evidence-role` asks about.
    pub const fn risk_routing(&self) -> &BTreeMap<String, PolicyField<bool>> {
        &self.risk_routing
    }

    /// `risk_routing` as the policy writes it.
    pub(crate) fn risk_routing_json(&self) -> BTreeMap<String, serde_json::Value> {
        self.risk_routing
            .iter()
            .map(|(key, value)| (key.clone(), field_json(value)))
            .collect()
    }
}

/// `value` as a section, with a problem for each entry of it that is not one. The rules keep their YAML: [`rules`] reads
/// them.
pub(crate) fn section(value: &Value, problems: &mut Vec<LintProblem>) -> LintSection {
    let mut section = LintSection::default();
    let mut wrong_entry = |entry: &str, detail: String| {
        problems.push(LintProblem {
            entry: entry.to_string(),
            detail,
        });
    };
    let Some(keys) = value.as_mapping() else {
        wrong_entry(
            "lint",
            wrong(value, "a mapping of `rules` and `exclude_lanes`"),
        );
        return section;
    };
    for (key, value) in keys {
        match key.as_str() {
            Some("exclude_lanes") => match slugs(value) {
                Ok(lanes) => section.exclude_lanes = lanes,
                Err(detail) => wrong_entry("lint.exclude_lanes", detail),
            },
            Some("rules") => match value.as_mapping() {
                Some(rules) => section.rules.extend(
                    rules
                        .iter()
                        .map(|(name, setting)| (shown(name), setting.clone())),
                ),
                None => wrong_entry("lint.rules", wrong(value, "a mapping of rules to levels")),
            },
            _ => wrong_entry(
                &format!("lint.{}", shown(key)),
                "no such key (expected one of: rules, exclude_lanes)".to_string(),
            ),
        }
    }
    section
}

/// The rules `section` writes, each entry that is wrong a problem and its rule at the default.
pub(crate) fn rules(
    section: &LintSection,
    predicates: &Predicates<'_>,
    problems: &mut Vec<LintProblem>,
) -> BTreeMap<RuleId, Setting> {
    let mut found = BTreeMap::new();
    for (name, value) in &section.rules {
        let entry = format!("lint.rules.{name}");
        let Some(rule) = RuleId::parse(name) else {
            let detail = if FIXED_BRIEF_RULES.contains(&name.as_str()) {
                format!(
                    "`{name}` takes no level: it says that a record is false or that its writer had no right, so it always answers as it does; remove the entry"
                )
            } else {
                let names: Vec<&str> = RULES.iter().map(|spec| spec.id.as_str()).collect();
                format!(
                    "`{name}` is no lint rule, and what a rule does not name cannot be given a level (the rules: {})",
                    names.join(", ")
                )
            };
            problems.push(LintProblem { entry, detail });
            continue;
        };
        let before = problems.len();
        let setting = setting(rule, value, predicates, &entry, problems);
        found.insert(
            rule,
            if problems.len() == before {
                setting
            } else {
                Setting::default_of(rule)
            },
        );
    }
    found
}

/// One entry of `rules`: a level, or a mapping of `level` and `options`.
fn setting(
    rule: RuleId,
    value: &Value,
    predicates: &Predicates<'_>,
    entry: &str,
    problems: &mut Vec<LintProblem>,
) -> Setting {
    let levels = || {
        let words: Vec<&str> = Level::ALL.iter().map(|level| level.as_str()).collect();
        format!("a level ({})", words.join(", "))
    };
    let mut problem = |entry: String, detail: String| problems.push(LintProblem { entry, detail });
    let empty = Mapping::new();
    let (level, options) = match value {
        Value::Mapping(keys) => {
            for key in keys.keys().map(shown) {
                if !["level", "options"].contains(&key.as_str()) {
                    problem(
                        format!("{entry}.{key}"),
                        "no such key (expected `level`, and `options` where the rule takes any)"
                            .to_string(),
                    );
                }
            }
            let level = match keys.get("level") {
                None => {
                    problem(
                        format!("{entry}.level"),
                        format!("`level` is missing: write {}", levels()),
                    );
                    None
                }
                Some(word) => {
                    let level = word.as_str().and_then(Level::parse);
                    if level.is_none() {
                        problem(format!("{entry}.level"), wrong(word, &levels()));
                    }
                    level
                }
            };
            let options = keys.get("options").map_or(&empty, |options| {
                options.as_mapping().unwrap_or_else(|| {
                    problem(
                        format!("{entry}.options"),
                        wrong(options, "a mapping of option names to values"),
                    );
                    &empty
                })
            });
            (level, options)
        }
        other => {
            let level = other.as_str().and_then(Level::parse);
            if level.is_none() {
                problem(
                    entry.to_string(),
                    wrong(other, &format!("{} or `{{ level, options }}`", levels())),
                );
            }
            (level, &empty)
        }
    };
    // Without a level nothing is asked, so no option is missing either.
    let level = level.unwrap_or(Level::Off);
    Setting {
        level,
        options: Options::read(rule, level, options, predicates, entry, problems),
    }
}

/// What one policy document sets.
#[derive(Debug, Clone)]
pub(crate) struct Stated {
    pub(crate) settings: Settings,
    /// The rules the document writes.
    pub(crate) written: BTreeSet<RuleId>,
}

/// The settings of `section`, beside the `risk_routing` of its document.
pub(crate) fn stated(
    section: &LintSection,
    risk_routing: BTreeMap<String, PolicyField<bool>>,
    predicates: &Predicates<'_>,
    problems: &mut Vec<LintProblem>,
) -> Stated {
    let rules = rules(section, predicates, problems);
    let mut exclude_lanes = section.exclude_lanes.clone();
    exclude_lanes.sort();
    exclude_lanes.dedup();
    let mut settings = Settings {
        exclude_lanes,
        risk_routing,
        ..Settings::default()
    };
    let written = rules.keys().copied().collect();
    settings.rules.extend(rules);
    Stated { settings, written }
}

/// Where a policy document sets the rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// In its `lint` section.
    Section,
    /// In the keys the section replaces.
    OldKeys { rounds_since: Option<DateTime<Utc>> },
    /// Nowhere: every rule has its default.
    Neither,
}

/// A policy document, read for its rules.
#[derive(Debug, Clone)]
pub(crate) struct Document {
    pub(crate) stated: Stated,
    pub(crate) kind: Kind,
}

impl Document {
    /// The document `value`, whose `risk_routing` is `risk_routing`. It may be one approved before 0.73, so its old keys are
    /// read where it has no section. `None` when one of them does not read.
    fn of(
        value: &Value,
        risk_routing: BTreeMap<String, PolicyField<bool>>,
        predicates: &Predicates<'_>,
        problems: &mut Vec<LintProblem>,
    ) -> Option<Self> {
        let (section, kind) = if let Some(lint) = value.get("lint") {
            (section(lint, problems), Kind::Section)
        } else {
            match moved_with(value, predicates).ok()? {
                Some(Moved {
                    lint, rounds_since, ..
                }) => (lint, Kind::OldKeys { rounds_since }),
                None => (LintSection::default(), Kind::Neither),
            }
        };
        Some(Self {
            stated: stated(&section, risk_routing, predicates, problems),
            kind,
        })
    }

    /// The policy text `text`: `None` when it is no YAML or an old key of it does not read, `Err` with what is wrong with
    /// its section. A key of `risk_routing` that does not read routes nothing, as in the policy itself.
    pub(crate) fn read(
        text: &str,
        predicates: &Predicates<'_>,
    ) -> Result<Option<Self>, Vec<LintProblem>> {
        let Ok(value) = serde_yaml::from_str::<Value>(text) else {
            return Ok(None);
        };
        let routing = value
            .get("risk_routing")
            .and_then(Value::as_mapping)
            .into_iter()
            .flatten()
            .filter_map(|(key, value)| {
                Some((
                    key.as_str()?.to_string(),
                    field(value, predicates, ROUTED).ok()?,
                ))
            })
            .collect();
        let mut problems = Vec::new();
        let document = Self::of(&value, routing, predicates, &mut problems);
        if problems.is_empty() {
            Ok(document)
        } else {
            Err(problems)
        }
    }
}
