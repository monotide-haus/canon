//! How canon shows the lint rules of a policy: every rule with its level, its options and since when it is so. The commands
//! that show a policy share it, so a rule reads the same everywhere.

use std::collections::BTreeMap;

use canon_gate::lint::{Level, LintPolicy, Since, RULES};
use chrono::SecondsFormat;
use schemars::JsonSchema;
use serde::Serialize;

/// One lint rule as the policy in force sets it, or at its default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleLine {
    pub rule: &'static str,
    pub level: Level,
    /// Every option the rule takes, by name, with the value it has.
    #[schemars(with = "BTreeMap<String, OptionValue>")]
    pub options: BTreeMap<String, serde_json::Value>,
    /// The level of the rule in a policy that does not write it.
    pub default: Level,
    pub since: RuleSince,
}

/// The shapes the value of an option has in an answer, for the schema: `Options::to_json` writes them.
#[derive(Debug, JsonSchema)]
#[serde(untagged)]
pub enum OptionValue {
    Flag(bool),
    Number(f64),
    /// `all`, or a word such as the strength of a binding.
    Word(String),
    /// Statuses, cases or lanes.
    Names(Vec<String>),
    /// A value decided for each scenario by a CEL expression.
    Predicate {
        cel: String,
    },
}

/// Since when a rule has the level and the options it has now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RuleSince {
    /// Always: it judges every record.
    Beginning,
    /// The policy was approved with them at `at`; an earlier record is judged by what was approved then.
    Approval { at: String },
    /// No approval covers them yet: they judge what is written now and no earlier record.
    Unapproved,
}

impl std::fmt::Display for RuleSince {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Beginning => f.write_str("from the beginning"),
            Self::Approval { at } => write!(f, "since {at}"),
            Self::Unapproved => f.write_str("not approved yet"),
        }
    }
}

impl std::fmt::Display for RuleLine {
    /// `review-rounds: error (max_rounds: 3), default off, since 2026-12-30T09:00:00Z`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {}",
            self.rule,
            setting_text(self.level, &self.options)
        )?;
        if self.level != self.default {
            write!(f, ", default {}", self.default)?;
        }
        write!(f, ", {}", self.since)
    }
}

/// `error (max_rounds: 3)`.
pub(crate) fn setting_text(level: Level, options: &BTreeMap<String, serde_json::Value>) -> String {
    if options.is_empty() {
        return level.to_string();
    }
    let options: Vec<String> = options
        .iter()
        .map(|(name, value)| match value.as_str() {
            Some(text) if !text.is_empty() => format!("{name}: {text}"),
            _ => format!("{name}: {value}"),
        })
        .collect();
    format!("{level} ({})", options.join(", "))
}

/// Every rule, in the order of the table of rules.
pub fn rules(lint: &LintPolicy) -> Vec<RuleLine> {
    RULES
        .iter()
        .map(|spec| {
            let setting = lint.now(spec.id);
            RuleLine {
                rule: spec.id.as_str(),
                level: setting.level,
                options: setting.options.to_json(),
                default: spec.default,
                since: match lint.since(spec.id) {
                    Since::Beginning => RuleSince::Beginning,
                    Since::Approval(at) => RuleSince::Approval {
                        at: at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
                    },
                    Since::Unapproved => RuleSince::Unapproved,
                },
            }
        })
        .collect()
}

/// `lines` as the text answer of a command writes them: one rule a line, under `rules:`.
pub fn text(lines: &[RuleLine]) -> String {
    let mut out = String::from("rules:\n");
    for line in lines {
        out.push_str(&format!("  {line}\n"));
    }
    out
}
