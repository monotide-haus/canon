//! `lint:` of `.canon/policy.yaml`: a level, and the options, of each rule that judges the process or the shape of a true
//! record.
//!
//! The names of the rules, their defaults and the options each one takes are canon-gate's (`canon_gate::lint`), which
//! also says what is wrong with a section. The types here are its shape: what the published schema describes and what the
//! approval of the policy keeps ([`crate::files::approval::PolicyHistoryStep`]).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a rule that is broken does, from the least to the most.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Not asked.
    Off,
    /// In `--json` only.
    Hint,
    /// Counted in the text, whole in `--json`.
    Info,
    /// Said, and never holds anything.
    Warn,
    /// Fails the gate and refuses the write.
    Error,
}

impl Level {
    pub const ALL: [Self; 5] = [Self::Off, Self::Hint, Self::Info, Self::Warn, Self::Error];

    /// The level as the policy spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Hint => "hint",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == word)
    }

    /// Whether a rule broken at this level fails the gate and refuses a write. No other level holds anything, anywhere.
    pub const fn blocks(self) -> bool {
        matches!(self, Self::Error)
    }
}

impl std::fmt::Display for Level {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `lint:`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LintSection {
    /// The scenario lanes that the rules about scenarios leave out, as kebab slugs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_lanes: Vec<String>,
    /// The rules the policy sets, by name: a level, or a level with options. A rule that is not here has its default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(with = "BTreeMap<String, RuleEntry>")]
    pub rules: BTreeMap<String, serde_yaml::Value>,
}

/// One entry of `lint.rules`, as the schema describes it. canon-gate reads the YAML itself, to name what is wrong.
#[derive(Debug, JsonSchema)]
#[schemars(untagged)]
pub enum RuleEntry {
    Level(Level),
    LevelAndOptions(LevelAndOptions),
}

/// A level with the options of its rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LevelAndOptions {
    pub level: Level,
    /// What the rule asks, by the name of the option.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_are_ordered_and_only_error_blocks() {
        assert!(Level::ALL.is_sorted());
        for level in Level::ALL {
            assert_eq!(Level::parse(level.as_str()), Some(level));
            assert_eq!(level.blocks(), level == Level::Error);
        }
        assert_eq!(Level::parse("require"), None);
    }
}
