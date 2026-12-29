//! What each rule asks beside its level: one shape per rule, its defaults, and how it is read from YAML and written to
//! JSON.

use std::cell::OnceCell;
use std::collections::BTreeMap;

use canon_model::files::lint::Level;
use canon_model::files::policy_yaml::FlatOrCel;
use canon_model::SubjectStatus;
use canon_policy::{bindings_for, compile, BindingSet, SchemaRegistry};
use serde_json::json;
use serde_yaml::Value;

use super::resolve::LintProblem;
use super::rules::RuleId;
use crate::policy::{
    is_kebab_slug, subject_status_from_str, subject_status_name, PolicyField, POLICY_BINDING_KIND,
    SUBJECT_STATUS_NAMES,
};

/// How many commits passing evidence may be behind, where `evidence-stale` says nothing of it.
pub const DEFAULT_MAX_COMMITS_BEHIND: u32 = 50;

/// Whether passing evidence goes stale when its files change, where `evidence-stale` says nothing of it.
pub const DEFAULT_SURFACE_SCOPED: bool = true;

/// How many UTC days a default-branch `ci_run` may age after code changes before `ci-run-stale` flags it.
pub const DEFAULT_MAX_RUN_AGE_DAYS: u32 = 7;

/// How strongly an `EvidenceRecord` is bound to something canon can check, weakest first. Canon never runs a test: it reads
/// files the team's own runner (or agent) already produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BindingStrength {
    /// No attachment: a claim naming a test (`--ref`) only.
    Attested,
    /// At least one file bound by sha256 (any format: a report, a trace, screenshots, an agent QA log).
    Artifact,
    /// A parsed test report whose matched case passed.
    Report,
}

impl BindingStrength {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Attested => "attested",
            Self::Artifact => "artifact",
            Self::Report => "report",
        }
    }
}

/// A sampling rate in `[0, 1]`, finite by construction (so `Eq` holds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuditRate(f64);

impl Eq for AuditRate {}

impl AuditRate {
    /// `None` unless `rate` is finite and within `[0, 1]`.
    pub fn new(rate: f64) -> Option<Self> {
        (rate.is_finite() && (0.0..=1.0).contains(&rate)).then_some(Self(rate))
    }

    pub fn get(self) -> f64 {
        self.0
    }
}

/// Whose scenarios `canon gate check` asks a rule about, by the status of their subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Every scenario, one without a subject included.
    All,
    /// The scenarios of a subject in one of these statuses. An empty list asks about none: the rule then holds only where it
    /// is asked whatever the scope is, as at a ship.
    Statuses(Vec<SubjectStatus>),
}

impl Scope {
    /// Whether a subject at `status` is in the scope.
    pub fn covers(&self, status: SubjectStatus) -> bool {
        match self {
            Self::All => true,
            Self::Statuses(statuses) => statuses.contains(&status),
        }
    }

    /// Whether the scope is a list with a status in it, which a scenario of a missing subject cannot be placed in.
    pub fn lists_statuses(&self) -> bool {
        matches!(self, Self::Statuses(statuses) if !statuses.is_empty())
    }

    fn claimed_done() -> Self {
        Self::Statuses(vec![SubjectStatus::Verifying, SubjectStatus::Shipped])
    }

    fn read(value: &Value) -> Result<Self, String> {
        if value.as_str() == Some("all") {
            return Ok(Self::All);
        }
        let expected = || {
            format!(
                "`all` or a list of subject statuses ({})",
                SUBJECT_STATUS_NAMES.join(", ")
            )
        };
        let names = value
            .as_sequence()
            .ok_or_else(|| wrong(value, &expected()))?;
        let mut statuses = Vec::with_capacity(names.len());
        for name in names {
            statuses.push(
                name.as_str()
                    .and_then(subject_status_from_str)
                    .ok_or_else(|| wrong(name, &expected()))?,
            );
        }
        // Lifecycle order, each once: the same scope written another way is no change of the policy.
        statuses.sort_by_key(|status| {
            SUBJECT_STATUS_NAMES
                .iter()
                .position(|name| *name == subject_status_name(*status))
        });
        statuses.dedup();
        Ok(Self::Statuses(statuses))
    }

    fn json(&self) -> serde_json::Value {
        match self {
            Self::All => json!("all"),
            Self::Statuses(statuses) => statuses
                .iter()
                .map(|status| subject_status_name(*status))
                .collect(),
        }
    }
}

/// The options of one rule, each with its value: what the policy wrote or the default.
#[derive(Debug, Clone)]
pub enum Options {
    /// The rule takes none.
    NoOptions,
    ReviewRounds {
        /// `None` only for a rule that is off.
        max_rounds: Option<u32>,
    },
    ReviewMissing {
        scope: Scope,
        distinct_actor: bool,
    },
    OpenBlocker {
        scope: Scope,
    },
    BlockerUnverified {
        scope: Scope,
        distinct_actor: bool,
    },
    /// `evidence-missing`, `evidence-divergent` and `evidence-steps`.
    Scoped {
        scope: Scope,
    },
    CaseMissing {
        scope: Scope,
        cases: Vec<String>,
    },
    Stale {
        max_commits_behind: PolicyField<u32>,
        surface_scoped: PolicyField<bool>,
    },
    CiRunStale {
        max_run_age_days: u32,
    },
    ProofLevel {
        scope: Scope,
    },
    Binding {
        strength: BindingStrength,
        /// Empty for any case.
        cases: Vec<String>,
        /// Empty for any lane.
        lanes: Vec<String>,
        scope: Scope,
    },
    CiRun {
        scope: Scope,
        min_cases: Option<u64>,
    },
    Audit {
        /// `None` only for a rule that is off.
        rate: Option<AuditRate>,
        seed: String,
        scope: Scope,
    },
}

/// Two are equal when they are written the same, a predicate by its text.
impl PartialEq for Options {
    fn eq(&self, other: &Self) -> bool {
        self.to_json() == other.to_json()
    }
}

impl Options {
    /// What `rule` asks when the policy gives it no option.
    pub fn default_of(rule: RuleId) -> Self {
        match rule {
            RuleId::REVIEW_ROUNDS => Self::ReviewRounds { max_rounds: None },
            RuleId::REVIEW_MISSING => Self::ReviewMissing {
                scope: Scope::claimed_done(),
                distinct_actor: true,
            },
            RuleId::OPEN_BLOCKER => Self::OpenBlocker {
                scope: Scope::claimed_done(),
            },
            RuleId::BLOCKER_UNVERIFIED => Self::BlockerUnverified {
                scope: Scope::claimed_done(),
                distinct_actor: true,
            },
            RuleId::EVIDENCE_MISSING | RuleId::EVIDENCE_DIVERGENT => Self::Scoped {
                scope: Scope::Statuses(Vec::new()),
            },
            RuleId::EVIDENCE_STEPS => Self::Scoped { scope: Scope::All },
            RuleId::CASE_MISSING => Self::CaseMissing {
                scope: Scope::All,
                cases: Vec::new(),
            },
            RuleId::EVIDENCE_STALE => Self::Stale {
                max_commits_behind: PolicyField::Flat(DEFAULT_MAX_COMMITS_BEHIND),
                surface_scoped: PolicyField::Flat(DEFAULT_SURFACE_SCOPED),
            },
            RuleId::CI_RUN_STALE => Self::CiRunStale {
                max_run_age_days: DEFAULT_MAX_RUN_AGE_DAYS,
            },
            RuleId::PROOF_LEVEL => Self::ProofLevel {
                scope: Scope::claimed_done(),
            },
            RuleId::EVIDENCE_BINDING => Self::Binding {
                strength: BindingStrength::Artifact,
                cases: Vec::new(),
                lanes: Vec::new(),
                scope: Scope::All,
            },
            RuleId::CI_RUN => Self::CiRun {
                scope: Scope::Statuses(vec![SubjectStatus::Shipped]),
                min_cases: None,
            },
            RuleId::AUDIT_MISSING => Self::Audit {
                rate: None,
                seed: String::new(),
                scope: Scope::claimed_done(),
            },
            _ => Self::NoOptions,
        }
    }

    /// The scope, of a rule that has one.
    pub fn scope(&self) -> Option<&Scope> {
        match self {
            Self::ReviewMissing { scope, .. }
            | Self::OpenBlocker { scope }
            | Self::BlockerUnverified { scope, .. }
            | Self::Scoped { scope }
            | Self::CaseMissing { scope, .. }
            | Self::ProofLevel { scope }
            | Self::Binding { scope, .. }
            | Self::CiRun { scope, .. }
            | Self::Audit { scope, .. } => Some(scope),
            Self::NoOptions
            | Self::ReviewRounds { .. }
            | Self::Stale { .. }
            | Self::CiRunStale { .. } => None,
        }
    }

    /// The names the rule takes.
    const fn names(&self) -> &'static [&'static str] {
        match self {
            Self::NoOptions => &[],
            Self::ReviewRounds { .. } => &["max_rounds"],
            Self::ReviewMissing { .. } | Self::BlockerUnverified { .. } => {
                &["scope", "distinct_actor"]
            }
            Self::OpenBlocker { .. } | Self::Scoped { .. } | Self::ProofLevel { .. } => &["scope"],
            Self::CaseMissing { .. } => &["scope", "cases"],
            Self::Stale { .. } => &["max_commits_behind", "surface_scoped"],
            Self::CiRunStale { .. } => &["max_run_age_days"],
            Self::Binding { .. } => &["strength", "cases", "lanes", "scope"],
            Self::CiRun { .. } => &["scope", "min_cases"],
            Self::Audit { .. } => &["rate", "seed", "scope"],
        }
    }

    /// The options of `rule` at `level` as `written` gives them, the rest at their defaults. Each one that is wrong is a
    /// problem of the entry `entry` and keeps its default.
    pub(crate) fn read(
        rule: RuleId,
        level: Level,
        written: &serde_yaml::Mapping,
        predicates: &Predicates<'_>,
        entry: &str,
        problems: &mut Vec<LintProblem>,
    ) -> Self {
        let mut options = Self::default_of(rule);
        for (key, value) in written {
            let name = shown(key);
            if let Err(detail) = options.set(rule, &name, value, predicates) {
                problems.push(LintProblem {
                    entry: format!("{entry}.options.{name}"),
                    detail,
                });
            }
        }
        // A rule that is off asks nothing, so it may leave out what it could not ask without.
        let missing = match &options {
            Self::ReviewRounds { max_rounds: None } => Some(("max_rounds", ROUNDS)),
            Self::Audit { rate: None, .. } => Some(("rate", RATE)),
            _ => None,
        };
        if let Some((name, expected)) = missing.filter(|_| level != Level::Off) {
            let entry = format!("{entry}.options.{name}");
            // One that is there and wrong is named already.
            if problems.iter().all(|problem| problem.entry != entry) {
                problems.push(LintProblem {
                    entry,
                    detail: format!("`{rule}` needs the option `{name}`: {expected}"),
                });
            }
        }
        options
    }

    fn set(
        &mut self,
        rule: RuleId,
        name: &str,
        value: &Value,
        predicates: &Predicates<'_>,
    ) -> Result<(), String> {
        match (&mut *self, name) {
            (Self::ReviewRounds { max_rounds }, "max_rounds") => {
                *max_rounds = Some(
                    value
                        .as_u64()
                        .filter(|count| *count >= 1)
                        .and_then(|count| u32::try_from(count).ok())
                        .ok_or_else(|| wrong(value, ROUNDS))?,
                );
            }
            (
                Self::ReviewMissing { scope, .. }
                | Self::OpenBlocker { scope }
                | Self::BlockerUnverified { scope, .. }
                | Self::Scoped { scope }
                | Self::CaseMissing { scope, .. }
                | Self::ProofLevel { scope }
                | Self::Binding { scope, .. }
                | Self::CiRun { scope, .. }
                | Self::Audit { scope, .. },
                "scope",
            ) => *scope = Scope::read(value)?,
            (
                Self::ReviewMissing { distinct_actor, .. }
                | Self::BlockerUnverified { distinct_actor, .. },
                "distinct_actor",
            ) => {
                *distinct_actor = value
                    .as_bool()
                    .ok_or_else(|| wrong(value, "`true` or `false`"))?;
            }
            (Self::CaseMissing { cases, .. } | Self::Binding { cases, .. }, "cases") => {
                *cases = slugs(value)?;
            }
            (Self::Binding { lanes, .. }, "lanes") => *lanes = slugs(value)?,
            (Self::Binding { strength, .. }, "strength") => {
                *strength = match value.as_str() {
                    Some("artifact") => BindingStrength::Artifact,
                    Some("report") => BindingStrength::Report,
                    _ => return Err(wrong(value, "`artifact` or `report`")),
                };
            }
            (
                Self::Stale {
                    max_commits_behind, ..
                },
                "max_commits_behind",
            ) => {
                *max_commits_behind = field(
                    value,
                    predicates,
                    "a whole number of 0 or more, or `{cel: <expression>}`",
                )?;
            }
            (Self::Stale { surface_scoped, .. }, "surface_scoped") => {
                *surface_scoped = field(value, predicates, ROUTED)?;
            }
            (Self::CiRunStale { max_run_age_days }, "max_run_age_days") => {
                *max_run_age_days = value
                    .as_u64()
                    .filter(|days| *days >= 1)
                    .and_then(|days| u32::try_from(days).ok())
                    .ok_or_else(|| wrong(value, ROUNDS))?;
            }
            (Self::CiRun { min_cases, .. }, "min_cases") => {
                *min_cases = Some(
                    value
                        .as_u64()
                        .filter(|count| *count >= 1)
                        .ok_or_else(|| wrong(value, "a whole number of 1 or more"))?,
                );
            }
            (Self::Audit { rate, .. }, "rate") => {
                *rate = Some(
                    value
                        .as_f64()
                        .and_then(AuditRate::new)
                        .ok_or_else(|| wrong(value, RATE))?,
                );
            }
            (Self::Audit { seed, .. }, "seed") => {
                *seed = value
                    .as_str()
                    .ok_or_else(|| wrong(value, "a text"))?
                    .to_string();
            }
            (options, _) => {
                let names = options.names();
                return Err(if names.is_empty() {
                    format!("`{rule}` takes no options")
                } else {
                    format!(
                        "`{name}` is no option of `{rule}` (expected one of: {})",
                        names.join(", ")
                    )
                });
            }
        }
        Ok(())
    }

    /// Every option with its value, by name: what an approval keeps and a read-back shows. One without a value is left out.
    pub fn to_json(&self) -> BTreeMap<String, serde_json::Value> {
        let written: Vec<(&str, serde_json::Value)> = match self {
            Self::NoOptions => Vec::new(),
            Self::ReviewRounds { max_rounds } => max_rounds
                .iter()
                .map(|n| ("max_rounds", json!(n)))
                .collect(),
            Self::ReviewMissing {
                scope,
                distinct_actor,
            }
            | Self::BlockerUnverified {
                scope,
                distinct_actor,
            } => vec![
                ("scope", scope.json()),
                ("distinct_actor", json!(distinct_actor)),
            ],
            Self::OpenBlocker { scope } | Self::Scoped { scope } | Self::ProofLevel { scope } => {
                vec![("scope", scope.json())]
            }
            Self::CaseMissing { scope, cases } => {
                vec![("scope", scope.json()), ("cases", json!(cases))]
            }
            Self::Stale {
                max_commits_behind,
                surface_scoped,
            } => vec![
                ("max_commits_behind", field_json(max_commits_behind)),
                ("surface_scoped", field_json(surface_scoped)),
            ],
            Self::CiRunStale { max_run_age_days } => {
                vec![("max_run_age_days", json!(max_run_age_days))]
            }
            Self::Binding {
                strength,
                cases,
                lanes,
                scope,
            } => vec![
                ("strength", json!(strength.as_str())),
                ("cases", json!(cases)),
                ("lanes", json!(lanes)),
                ("scope", scope.json()),
            ],
            Self::CiRun { scope, min_cases } => [("scope", scope.json())]
                .into_iter()
                .chain(min_cases.map(|n| ("min_cases", json!(n))))
                .collect(),
            Self::Audit { rate, seed, scope } => rate
                .map(|rate| ("rate", json!(rate.get())))
                .into_iter()
                .chain([("seed", json!(seed)), ("scope", scope.json())])
                .collect(),
        };
        written
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect()
    }
}

const ROUNDS: &str = "a whole number of 1 or more";
const RATE: &str = "a number from 0 to 1";
/// What `surface_scoped` and a key of `risk_routing` take.
pub(crate) const ROUTED: &str = "`true`, `false`, or `{cel: <expression>}`";

/// What a `{cel: …}` value is compiled against. The bindings cost the schemas of every record, so a caller without them pays
/// only when there is a predicate.
#[derive(Debug)]
pub(crate) enum Predicates<'a> {
    /// The bindings of the caller's registry; `None` for a registry without the records predicates read.
    Given(Option<&'a BindingSet>),
    Loaded(OnceCell<BindingSet>),
}

impl Predicates<'_> {
    /// Those of canon's own schemas, made when the first predicate asks.
    pub(crate) const fn on_demand() -> Self {
        Self::Loaded(OnceCell::new())
    }

    fn bindings(&self) -> Option<&BindingSet> {
        match self {
            Self::Given(bindings) => *bindings,
            Self::Loaded(cell) => Some(
                cell.get_or_init(|| bindings_for(POLICY_BINDING_KIND, &SchemaRegistry::load())),
            ),
        }
    }
}

/// A value written flat or as a predicate.
pub(crate) fn field<T: serde::de::DeserializeOwned>(
    value: &Value,
    predicates: &Predicates<'_>,
    expected: &str,
) -> Result<PolicyField<T>, String> {
    // `{cel: …}` alone says predicate: with another key beside it nothing would read that key.
    let one_key = value.as_mapping().is_none_or(|keys| keys.len() == 1);
    let read = one_key
        .then(|| serde_yaml::from_value::<FlatOrCel<T>>(value.clone()).ok())
        .flatten();
    match read {
        Some(FlatOrCel::Flat(flat)) => Ok(PolicyField::Flat(flat)),
        Some(FlatOrCel::Cel(spec)) => {
            let bindings = predicates
                .bindings()
                .ok_or("the records a predicate reads have no schema here")?;
            compile(&spec.cel, bindings)
                .map(PolicyField::Cel)
                .map_err(|errors| {
                    format!(
                        "the predicate `{}` is wrong: {}",
                        spec.cel,
                        errors
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                })
        }
        None => Err(wrong(value, expected)),
    }
}

/// `field` as the policy writes it.
pub(crate) fn field_json<T: serde::Serialize>(field: &PolicyField<T>) -> serde_json::Value {
    match field {
        PolicyField::Flat(value) => json!(value),
        PolicyField::Cel(compiled) => json!({ "cel": compiled.source() }),
    }
}

/// A list of kebab slugs, sorted and each once: another order of the same names is no change of the policy.
pub(crate) fn slugs(value: &Value) -> Result<Vec<String>, String> {
    const EXPECTED: &str = "a list of kebab-case names";
    let mut names = value
        .as_sequence()
        .ok_or_else(|| wrong(value, EXPECTED))?
        .iter()
        .map(|name| {
            name.as_str()
                .filter(|name| is_kebab_slug(name))
                .map(str::to_string)
                .ok_or_else(|| wrong(name, EXPECTED))
        })
        .collect::<Result<Vec<_>, _>>()?;
    names.sort();
    names.dedup();
    Ok(names)
}

pub(crate) fn wrong(value: &Value, expected: &str) -> String {
    format!("`{}` is not {expected}", shown(value))
}

/// A value as the policy writes it, on one line.
pub(crate) fn shown(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => serde_json::to_string(other).unwrap_or_else(|_| "?".to_string()),
    }
}
