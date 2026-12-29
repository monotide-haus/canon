//! The keys that set these rules before the `lint` section: `reviews`, `staleness`, `test_targets`, `spec_coverage` and
//! `experimental.evidence_binding`, and the section that asks the same.
//!
//! No policy in force is read here. `canon migrate` moves the keys, and the first approval of a policy with a `lint` section
//! reads them in the text approved before it, so that what they caught stays caught.

use canon_model::files::lint::LintSection;
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_yaml::{Mapping, Value};

use super::options::{shown, Predicates};
use super::resolve::{rules, LintProblem};
use super::rules::RuleId;

/// The top-level keys that moved into `lint`.
pub const OLD_KEYS: [&str; 5] = [
    "reviews",
    "staleness",
    "test_targets",
    "spec_coverage",
    "experimental",
];

/// The old keys the policy document `policy` still has, as one problem: canon reads neither them nor a `lint` section beside
/// them, and which of the two holds is a person's to say.
pub(crate) fn left(policy: &Value) -> Option<LintProblem> {
    let keys: Vec<&str> = OLD_KEYS
        .into_iter()
        .filter(|key| policy.get(key).is_some())
        .collect();
    (!keys.is_empty()).then(|| LintProblem {
        entry: keys.join(", "),
        detail: format!("the lint rules are set in `lint` since 0.73, and while an old key is left nothing of it or of `lint` is read; {MIGRATE}"),
    })
}

/// The way out of a policy with old keys.
const MIGRATE: &str =
    "run `canon migrate`, which moves the old keys once a person approves the plan";

/// The old keys of a policy as a `lint` section.
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub lint: LintSection,
    /// `reviews.since`: when `review-rounds` was turned on. Every other rule held from the beginning.
    pub rounds_since: Option<DateTime<Utc>>,
    /// The keys the policy has, which the section replaces.
    pub old_keys: Vec<&'static str>,
}

/// An old key that does not read. It is never moved with a guessed value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldKeyProblem {
    pub key: &'static str,
    pub detail: String,
}

impl std::fmt::Display for OldKeyProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "`{}`: {}", self.key, self.detail)
    }
}

/// The old keys of the policy document `policy` as the section that asks the same; `None` for a policy that has none of
/// them, `Err` with every key that does not read.
pub fn moved(policy: &Value) -> Result<Option<Moved>, Vec<OldKeyProblem>> {
    moved_with(policy, &Predicates::on_demand())
}

pub(crate) fn moved_with(
    policy: &Value,
    predicates: &Predicates<'_>,
) -> Result<Option<Moved>, Vec<OldKeyProblem>> {
    let mut sections = OLD_KEYS
        .into_iter()
        .filter_map(|key| Some((key, policy.get(key)?)))
        .peekable();
    if sections.peek().is_none() {
        return Ok(None);
    }
    let mut out = Moved {
        lint: LintSection::default(),
        rounds_since: None,
        old_keys: Vec::new(),
    };
    let mut problems = Vec::new();
    for (key, value) in sections {
        out.old_keys.push(key);
        // Each key alone, so that what is wrong with a value is said of the key it was written under.
        let mut lint = LintSection::default();
        let read = match key {
            "reviews" => reviews(value, &mut lint).map(|since| out.rounds_since = since),
            "staleness" => staleness(value, &mut lint),
            "test_targets" => test_targets(value, &mut lint),
            "spec_coverage" => spec_coverage(value, &mut lint),
            _ => experimental(value, &mut lint),
        };
        let mut wrong = Vec::new();
        rules(&lint, predicates, &mut wrong);
        problems.extend(
            read.err()
                .into_iter()
                .chain(wrong.into_iter().map(|problem| {
                    let option = problem.entry.rsplit_once(".options.");
                    option.map_or(problem.detail.clone(), |(_, option)| {
                        format!("`{option}`: {}", problem.detail)
                    })
                }))
                .map(|detail| OldKeyProblem { key, detail }),
        );
        if !lint.exclude_lanes.is_empty() {
            out.lint.exclude_lanes = lint.exclude_lanes;
        }
        out.lint.rules.append(&mut lint.rules);
    }
    if problems.is_empty() {
        Ok(Some(out))
    } else {
        Err(problems)
    }
}

/// The section `T` at `value`, which has to be a mapping: a key that is there and says `null` is no section.
fn typed<T: DeserializeOwned>(name: &str, value: &Value) -> Result<T, String> {
    if !value.is_mapping() {
        return Err(format!("`{name}` must be a mapping, got {}", shown(value)));
    }
    serde_yaml::from_value(value.clone()).map_err(|e| format!("`{name}`: {e}"))
}

/// Writes `rule` at `level` with those of `options` that have a value.
fn write<const N: usize>(
    lint: &mut LintSection,
    rule: RuleId,
    level: &str,
    options: [(&str, Option<Value>); N],
) {
    let options: Mapping = options
        .into_iter()
        .filter_map(|(name, value)| Some((name.into(), value?)))
        .collect();
    let setting = if options.is_empty() {
        level.into()
    } else {
        Value::Mapping(
            [
                ("level".into(), level.into()),
                ("options".into(), options.into()),
            ]
            .into_iter()
            .collect(),
        )
    };
    lint.rules.insert(rule.as_str().to_string(), setting);
}

fn list(names: &[String]) -> Value {
    names.iter().map(String::as_str).collect()
}

/// A list of statuses, where an empty one was every scenario.
fn scope(names: &[String]) -> Value {
    if names.is_empty() {
        "all".into()
    } else {
        list(names)
    }
}

/// The level of an old `mode`: `off`, `warn` or `require`, and `absent` without one.
fn level(name: &str, mode: Option<&Value>, absent: &'static str) -> Result<&'static str, String> {
    let Some(mode) = mode else {
        return Ok(absent);
    };
    match mode.as_str() {
        Some("off") => Ok("off"),
        Some("warn") => Ok("warn"),
        Some("require") => Ok("error"),
        _ => Err(format!("`{name}` is no mode, got {}", shown(mode))),
    }
}

fn reviews(value: &Value, lint: &mut LintSection) -> Result<Option<DateTime<Utc>>, String> {
    let section: ReviewsSection = typed("reviews", value)?;
    write(
        lint,
        RuleId::REVIEW_ROUNDS,
        "error",
        [("max_rounds", Some(section.max_rounds))],
    );
    section
        .since
        .map(|since| {
            let refused = |why: String| format!("`reviews.since` {why}, got {}", shown(&since));
            let time = canon_model::timestamp::parse(since.as_str().unwrap_or_default())
                .map_err(|e| refused(format!("is no time ({e})")))?;
            if time > Utc::now() {
                return Err(refused("must not be later than now".to_string()));
            }
            Ok(time)
        })
        .transpose()
}

fn staleness(value: &Value, lint: &mut LintSection) -> Result<(), String> {
    let keys = value
        .as_mapping()
        .ok_or_else(|| format!("`staleness` must be a mapping, got {}", shown(value)))?;
    if let Some(key) = keys
        .keys()
        .map(shown)
        .find(|key| !["max_commits_behind", "mode", "surface_scoped"].contains(&key.as_str()))
    {
        return Err(format!("`{key}` is no key of `staleness`"));
    }
    // a key written as `null` is unset
    let get = |name: &str| keys.get(name).filter(|value| !value.is_null());
    if keys.values().any(|value| !value.is_null()) {
        write(
            lint,
            RuleId::EVIDENCE_STALE,
            level("staleness.mode", get("mode"), "error")?,
            ["max_commits_behind", "surface_scoped"].map(|name| (name, get(name).cloned())),
        );
    }
    Ok(())
}

fn test_targets(value: &Value, lint: &mut LintSection) -> Result<(), String> {
    let keys = value
        .as_mapping()
        .ok_or_else(|| format!("`test_targets` must be a mapping, got {}", shown(value)))?;
    if let Some(key) = keys.keys().map(shown).find(|key| key != "mode") {
        return Err(format!("`{key}` is no key of `test_targets`"));
    }
    if let Some(mode) = keys.get("mode") {
        // `off` was never a mode of this key.
        let level = level("test_targets.mode", Some(mode), "warn")?;
        if level == "off" {
            return Err("`test_targets.mode` is `warn` or `require`, got off".to_string());
        }
        write(lint, RuleId::TEST_MISSING, level, []);
    }
    Ok(())
}

fn spec_coverage(value: &Value, lint: &mut LintSection) -> Result<(), String> {
    // This key alone was optional down to `null`.
    if value.is_null() {
        return Ok(());
    }
    let section: SpecCoverageSection = typed("spec_coverage", value)?;
    let asked = scope(&section.scope);
    if !section.scope.is_empty() {
        write(
            lint,
            RuleId::EVIDENCE_STEPS,
            "error",
            [("scope", Some(asked.clone()))],
        );
    }
    if section.require_evidence {
        for rule in [RuleId::EVIDENCE_MISSING, RuleId::EVIDENCE_DIVERGENT] {
            write(lint, rule, "error", [("scope", Some(asked.clone()))]);
        }
    }
    if !section.require_cases.is_empty() {
        write(
            lint,
            RuleId::CASE_MISSING,
            "error",
            [
                ("scope", Some(asked)),
                ("cases", Some(list(&section.require_cases))),
            ],
        );
    }
    lint.exclude_lanes = kebab("exclude_lanes", section.exclude_lanes)?;
    if let Some(value) = &section.require_review {
        require_review(value, lint)?;
    }
    if let Some(value) = &section.require_audit {
        let audit: RequireAuditSection = typed("require_audit", value)?;
        write(
            lint,
            RuleId::AUDIT_MISSING,
            "error",
            [
                ("rate", Some(audit.rate.into())),
                ("seed", (!audit.seed.is_empty()).then(|| audit.seed.into())),
                ("scope", audit.scope.as_deref().map(scope)),
            ],
        );
    }
    if let Some(value) = &section.require_ci_run {
        let ci_run: RequireCiRunSection = typed("require_ci_run", value)?;
        write(
            lint,
            RuleId::CI_RUN,
            "error",
            [
                ("scope", ci_run.scope.as_deref().map(scope)),
                ("min_cases", ci_run.min_cases),
            ],
        );
    }
    if let Some(value) = &section.require_proof {
        let proof: RequireProofSection = typed("require_proof", value)?;
        let level = level("require_proof.mode", proof.mode.as_ref(), "error")?;
        // Leaving the key out was the way to turn it off.
        if level == "off" {
            return Err("`require_proof.mode` is `require` or `warn`, got off".to_string());
        }
        write(
            lint,
            RuleId::PROOF_LEVEL,
            level,
            [("scope", proof.scope.as_deref().map(scope))],
        );
    }
    if section.disallow_unowned {
        write(lint, RuleId::SCENARIO_UNOWNED, "error", []);
    }
    if section.disallow_dangling_references {
        write(lint, RuleId::REFERENCE_DANGLING, "error", []);
    }
    Ok(())
}

fn require_review(value: &Value, lint: &mut LintSection) -> Result<(), String> {
    let review: RequireReviewSection = typed("require_review", value)?;
    let scope = review.scope.as_deref().map(scope);
    // The default needs no word.
    let distinct = (!review.distinct_actor).then(|| Value::from(false));
    write(
        lint,
        RuleId::REVIEW_MISSING,
        "error",
        [
            ("scope", scope.clone()),
            ("distinct_actor", distinct.clone()),
        ],
    );
    if review.block_on_findings {
        write(
            lint,
            RuleId::OPEN_BLOCKER,
            "error",
            [("scope", scope.clone())],
        );
        write(
            lint,
            RuleId::BLOCKER_UNVERIFIED,
            "error",
            [("scope", scope), ("distinct_actor", distinct)],
        );
    }
    Ok(())
}

fn experimental(value: &Value, lint: &mut LintSection) -> Result<(), String> {
    if value.is_null() {
        return Ok(());
    }
    let section: ExperimentalSection = typed("experimental", value)?;
    let Some(value) = &section.evidence_binding else {
        return Ok(());
    };
    let binding: EvidenceBindingSection = typed("experimental.evidence_binding", value)?;
    let mode = binding.mode.map(Value::from);
    let some = |names: Vec<String>| (!names.is_empty()).then(|| list(&names));
    write(
        lint,
        RuleId::EVIDENCE_BINDING,
        level("experimental.evidence_binding.mode", mode.as_ref(), "off")?,
        [
            ("strength", binding.strength.map(Value::from)),
            ("cases", some(binding.case)),
            ("lanes", some(binding.lane)),
            ("scope", some(binding.scope)),
        ],
    );
    Ok(())
}

/// The lanes, which no rule carries, so nothing else reads them.
fn kebab(name: &str, names: Vec<String>) -> Result<Vec<String>, String> {
    super::options::slugs(&list(&names))
        .map(|_| names)
        .map_err(|detail| format!("`{name}`: {detail}"))
}

/// A key that is there and says `null` is no key left out.
fn present<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

/// `spec_coverage:`. Strict: a misspelled key in an opt-in, security-adjacent section is loud, never ignored.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct SpecCoverageSection {
    #[serde(default)]
    require_evidence: bool,
    /// Subject statuses whose scenarios are in scope; empty is every scenario.
    #[serde(default)]
    scope: Vec<String>,
    /// Scenario lanes excluded, as kebab slugs.
    #[serde(default)]
    exclude_lanes: Vec<String>,
    /// `@case:` values every feature surface must carry, as kebab slugs.
    #[serde(default)]
    require_cases: Vec<String>,
    /// Kept as YAML until resolved, so `require_review: {}` (every default) and an explicit `null` can be told apart
    /// from a malformed body.
    #[serde(default, deserialize_with = "present")]
    require_review: Option<Value>,
    /// As `require_review`.
    #[serde(default, deserialize_with = "present")]
    require_audit: Option<Value>,
    /// As `require_review`.
    #[serde(default, deserialize_with = "present")]
    require_ci_run: Option<Value>,
    /// As `require_review`.
    #[serde(default, deserialize_with = "present")]
    require_proof: Option<Value>,
    /// `true`: fail closed on any non-excluded scenario with no owning `subject_id` (0.60).
    #[serde(default)]
    disallow_unowned: bool,
    /// `true`: fail closed on any non-retired unresolved committed ledger reference (0.60).
    #[serde(default)]
    disallow_dangling_references: bool,
}

/// `spec_coverage.require_review`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct RequireReviewSection {
    #[serde(default)]
    scope: Option<Vec<String>>,
    #[serde(default = "default_true")]
    distinct_actor: bool,
    #[serde(default = "default_true")]
    block_on_findings: bool,
}

fn default_true() -> bool {
    true
}

/// `spec_coverage.require_audit`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct RequireAuditSection {
    /// The share of in-scope scenarios sampled, 0 to 1.
    rate: f64,
    #[serde(default)]
    seed: String,
    #[serde(default)]
    scope: Option<Vec<String>>,
}

/// `spec_coverage.require_ci_run`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct RequireCiRunSection {
    #[serde(default)]
    scope: Option<Vec<String>>,
    /// The fewest cases a run may have run, 1 or more. Untyped so a `null`, a `0`, a negative number and a
    /// non-integer are each refused by name.
    #[serde(default, deserialize_with = "present")]
    min_cases: Option<Value>,
}

/// `spec_coverage.require_proof`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct RequireProofSection {
    #[serde(default)]
    scope: Option<Vec<String>>,
    /// `require` (the default) or `warn`. Untyped so a `null`, a number and an unknown word are each refused by name.
    #[serde(default, deserialize_with = "present")]
    mode: Option<Value>,
}

/// `reviews:` (0.61). Strict: an unknown key, a missing `max_rounds` or one that is not a whole number of at least 1, and
/// a `since` that names no time or a time later than now are each a malformed section.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct ReviewsSection {
    /// The highest review round a change may record in one stage (plan, code) without an escalation, 1 or more.
    /// Untyped so a `0`, a negative number, a fraction and a string are each refused by name.
    max_rounds: Value,
    /// The cap's start time (0.61.5): a date `YYYY-MM-DD` (00:00 UTC of that day) or an RFC 3339 date-time with `Z` or an
    /// offset, not later than now. Only a round recorded at or after it can break the cap, and a stage's limit is the
    /// larger of `max_rounds` and one past the highest round recorded before it. Untyped so a number, a `null` and an
    /// unknown word are each refused by name.
    #[serde(default, deserialize_with = "present")]
    since: Option<Value>,
}

/// `experimental:`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct ExperimentalSection {
    #[serde(default)]
    evidence_binding: Option<Value>,
}

/// `experimental.evidence_binding`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
struct EvidenceBindingSection {
    /// `off` (the default), `warn` or `require`.
    #[serde(default)]
    mode: Option<String>,
    /// `artifact` (the default) or `report`.
    #[serde(default)]
    strength: Option<String>,
    #[serde(default)]
    case: Vec<String>,
    #[serde(default)]
    lane: Vec<String>,
    #[serde(default)]
    scope: Vec<String>,
}
