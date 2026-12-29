//! What the approved policies asked over time, kept in the approval (`.canon/policy.approval.json`, `history`).
//!
//! A step holds only what an approval changed, so approving a policy again adds nothing for a rule that stayed as it was. A
//! policy without a `lint` section starts no history while it changes nothing a rule asks by: such a repository is judged as
//! before, and a canon that does not know the field still reads its approval.

use std::collections::BTreeSet;
use std::path::Path;

use canon_model::files::approval::{PolicyApproval, PolicyHistoryStep};
use canon_model::files::lint::{LevelAndOptions, LintSection};
use canon_model::paths::POLICY_APPROVAL_FILE;
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use serde_yaml::Value;

use super::options::{field, slugs, Predicates, ROUTED};
use super::problems_in;
use super::resolve::{rules, Document, Kind, LintProblem, Setting, Settings, Stated};
use super::rules::{RuleId, RULES};

/// What `.canon/policy.approval.json` under a repository says.
pub(crate) enum Approval {
    /// There is none.
    Never,
    Unreadable,
    Read(Box<PolicyApproval>),
}

impl Approval {
    pub(crate) fn under(repo: &Path) -> Self {
        match canon_store::eio::read_to_string(repo.join(POLICY_APPROVAL_FILE)) {
            Ok(text) => serde_json::from_str(&text)
                .map_or(Self::Unreadable, |read| Self::Read(Box::new(read))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::Never,
            Err(_) => Self::Unreadable,
        }
    }
}

/// Since when a rule has the setting it has now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    /// It never had another, or was carried over from a policy that asked the same: every record is judged by it.
    Beginning,
    /// The approval of this time.
    Approval(DateTime<Utc>),
    /// No approval covers it yet: it judges what is written now and no earlier record.
    Unapproved,
}

/// The settings in force after each approved step, the earliest first.
#[derive(Debug, Clone)]
pub struct History {
    /// What holds before the first step: every rule at its default.
    before: Settings,
    steps: Vec<(DateTime<Utc>, Settings)>,
}

impl History {
    /// No policy was ever approved.
    pub(crate) fn none() -> Self {
        Self {
            before: Settings::default(),
            steps: Vec::new(),
        }
    }

    /// `settings` were always in force.
    pub(crate) fn from_the_beginning(settings: Settings) -> Self {
        Self {
            before: Settings::default(),
            steps: vec![(DateTime::UNIX_EPOCH, settings)],
        }
    }

    /// The settings of a policy whose review round cap started at `rounds_since`, everything else always in force.
    pub(crate) fn of_old_keys(settings: Settings, rounds_since: Option<DateTime<Utc>>) -> Self {
        let Some(since) = rounds_since else {
            return Self::from_the_beginning(settings);
        };
        let mut earlier = settings.clone();
        earlier.rules.insert(
            RuleId::REVIEW_ROUNDS,
            Setting::default_of(RuleId::REVIEW_ROUNDS),
        );
        let mut history = Self::from_the_beginning(earlier);
        history.steps.push((since, settings));
        history
    }

    /// What an approval without a history says of a policy that has a `lint` section: it approved none of the rules, and
    /// `risk_routing`, which is older than the history, was always there.
    fn before_the_section(now: &Settings) -> Self {
        Self::from_the_beginning(Settings {
            risk_routing: now.risk_routing.clone(),
            ..Settings::default()
        })
    }

    /// The history `approval` gives the policy that says `now`. An approval that does not read is not taken for one without
    /// a history: `now` then judges every record, and the gate fails on the approval itself.
    pub(crate) fn in_force(
        approval: &Approval,
        now: &Stated,
        has_section: bool,
        predicates: &Predicates<'_>,
    ) -> Self {
        let always = || Self::from_the_beginning(now.settings.clone());
        match approval {
            Approval::Never if has_section => Self::none(),
            Approval::Never | Approval::Unreadable => always(),
            Approval::Read(approval) => match &approval.history {
                Some(steps) => Self::read(steps, predicates).unwrap_or_else(|_| always()),
                None if has_section => Self::before_the_section(&now.settings),
                None => always(),
            },
        }
    }

    /// What `approval`, whose history this is, left in force, which is what judges a record written since: its last
    /// step, and for an approval without a history the defaults, with the `risk_routing` of `now`, which is older than
    /// the history.
    pub(crate) fn last_approved(&self, approval: &PolicyApproval, now: &Settings) -> Settings {
        match &approval.history {
            Some(_) => self.latest().clone(),
            None => Self::before_the_section(now).latest().clone(),
        }
    }

    /// The history an approval keeps; `Err` says which step does not read.
    fn read(steps: &[PolicyHistoryStep], predicates: &Predicates<'_>) -> Result<Self, String> {
        let mut history = Self::none();
        for (index, step) in steps.iter().enumerate() {
            let wrong = |detail: String| format!("step {} of `history`: {detail}", index + 1);
            let at = canon_model::timestamp::parse_date_time(&step.at)
                .map_err(|e| wrong(format!("`at`: {e}")))?;
            if history.steps.last().is_some_and(|(before, _)| *before > at) {
                return Err(wrong(format!(
                    "`at` ({}) is earlier than the step before it",
                    step.at
                )));
            }
            let settings = applied(history.latest(), step, predicates).map_err(wrong)?;
            history.steps.push((at, settings));
        }
        Ok(history)
    }

    /// The rules that every record is asked as `now` asks them: no step had another setting, nor other shared keys.
    pub(crate) fn unchanged(&self, now: &Settings) -> BTreeSet<RuleId> {
        let from_the_beginning =
            matches!(self.steps.first(), Some((at, _)) if *at == DateTime::UNIX_EPOCH);
        let held: Vec<&Settings> = (!from_the_beginning)
            .then_some(&self.before)
            .into_iter()
            .chain(self.steps.iter().map(|(_, settings)| settings))
            .collect();
        let routing = now.risk_routing_json();
        if held.iter().any(|then| {
            then.exclude_lanes != now.exclude_lanes || then.risk_routing_json() != routing
        }) {
            return BTreeSet::new();
        }
        RULES
            .iter()
            .map(|spec| spec.id)
            .filter(|rule| held.iter().all(|then| then.rule(*rule) == now.rule(*rule)))
            .collect()
    }

    /// The settings the last approval left in force.
    fn latest(&self) -> &Settings {
        self.steps
            .last()
            .map_or(&self.before, |(_, settings)| settings)
    }

    /// The settings after each approved step, the earliest first.
    pub(crate) fn approved(&self) -> impl Iterator<Item = &Settings> {
        self.steps.iter().map(|(_, settings)| settings)
    }

    /// The settings approved at `at`. A time written without a fraction of a second, as the author of a scenario is
    /// written, stands for its whole second: what was written right after an approval is not judged as older than it.
    pub(crate) fn at(&self, at: DateTime<Utc>) -> &Settings {
        let whole = at.timestamp_subsec_nanos() == 0;
        self.steps
            .iter()
            .rfind(|(since, _)| *since <= at || whole && since.timestamp() <= at.timestamp())
            .map_or(&self.before, |(_, settings)| settings)
    }

    /// Since when `rule` has been `now` without a break.
    pub(crate) fn since(&self, rule: RuleId, now: &Setting) -> Since {
        self.since_when(|settings| settings.rule(rule) == now)
    }

    /// Since when `holds` has been true of the settings without a break.
    pub(crate) fn since_when(&self, holds: impl Fn(&Settings) -> bool) -> Since {
        let mut since = Since::Unapproved;
        for (at, settings) in self.steps.iter().rev() {
            if !holds(settings) {
                return since;
            }
            since = if *at == DateTime::UNIX_EPOCH {
                Since::Beginning
            } else {
                Since::Approval(*at)
            };
        }
        if holds(&self.before) {
            Since::Beginning
        } else {
            since
        }
    }

    /// The steps as an approval keeps them.
    fn to_steps(&self) -> Vec<PolicyHistoryStep> {
        let mut before = &self.before;
        let mut out = Vec::new();
        for (at, settings) in &self.steps {
            out.extend(changed(before, settings, *at, |_| true));
            before = settings;
        }
        out
    }
}

/// `before` with `step` on top.
fn applied(
    before: &Settings,
    step: &PolicyHistoryStep,
    predicates: &Predicates<'_>,
) -> Result<Settings, String> {
    fn yaml(value: &impl serde::Serialize) -> Result<Value, String> {
        serde_yaml::to_value(value).map_err(|e| e.to_string())
    }
    let mut settings = before.clone();
    let mut written = LintSection::default();
    for (name, setting) in &step.rules {
        if let Some(setting) = setting {
            written.rules.insert(name.clone(), yaml(setting)?);
        } else {
            let rule = RuleId::parse(name).ok_or_else(|| format!("`{name}` is no lint rule"))?;
            settings.rules.insert(rule, Setting::default_of(rule));
        }
    }
    let mut problems = Vec::new();
    settings
        .rules
        .extend(rules(&written, predicates, &mut problems));
    if let Some(problem) = problems.first() {
        return Err(problem.to_string());
    }
    if let Some(lanes) = &step.exclude_lanes {
        settings.exclude_lanes =
            slugs(&yaml(lanes)?).map_err(|detail| format!("`exclude_lanes`: {detail}"))?;
    }
    if let Some(routing) = &step.risk_routing {
        settings.risk_routing = routing
            .iter()
            .map(|(key, value)| {
                field(&yaml(value)?, predicates, ROUTED)
                    .map(|value| (key.clone(), value))
                    .map_err(|detail| format!("`risk_routing.{key}`: {detail}"))
            })
            .collect::<Result<_, String>>()?;
    }
    Ok(settings)
}

/// The step from `before` to `after`; `None` when nothing a rule asks by differs. A rule that `writes` says the policy does
/// not write went back to its default.
fn changed(
    before: &Settings,
    after: &Settings,
    at: DateTime<Utc>,
    writes: impl Fn(RuleId) -> bool,
) -> Option<PolicyHistoryStep> {
    let rules = RULES
        .iter()
        .map(|spec| spec.id)
        .filter(|rule| before.rule(*rule) != after.rule(*rule))
        .map(|rule| {
            let setting = writes(rule).then(|| {
                let Setting { level, options } = after.rule(rule);
                LevelAndOptions {
                    level: *level,
                    options: options.to_json(),
                }
            });
            (rule.as_str().to_string(), setting)
        })
        .collect();
    let routing = after.risk_routing_json();
    let step = PolicyHistoryStep {
        at: at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        rules,
        exclude_lanes: (before.exclude_lanes != after.exclude_lanes)
            .then(|| after.exclude_lanes.clone()),
        risk_routing: (before.risk_routing_json() != routing).then_some(routing),
    };
    (!step.rules.is_empty() || step.exclude_lanes.is_some() || step.risk_routing.is_some())
        .then_some(step)
}

/// What was approved before the approval being made.
#[derive(Debug, Clone, Copy)]
pub enum Before<'a> {
    /// Nothing.
    Never,
    /// An approval that keeps this history.
    History(&'a [PolicyHistoryStep]),
    /// This policy text, by an approval that keeps no history.
    Text(&'a str),
    /// A policy text that cannot be found any more, by an approval that keeps no history or one that does not read.
    Lost,
}

/// The history an approval writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextHistory {
    /// `None` while there is nothing to keep.
    pub steps: Option<Vec<PolicyHistoryStep>>,
    /// The text approved before could not be read, so its rules are taken as never approved: the rules in `steps` judge no
    /// record written before this approval.
    pub lost: bool,
}

/// The history that approving the policy `text` at `at` writes over `before`; `Err` with what is wrong with its lint
/// rules ([`problems_in`]).
pub fn next_history(
    text: &str,
    before: Before<'_>,
    at: DateTime<Utc>,
) -> Result<NextHistory, Vec<LintProblem>> {
    let problems = problems_in(text);
    if !problems.is_empty() {
        return Err(problems);
    }
    let predicates = Predicates::on_demand();
    let carried = NextHistory {
        steps: match before {
            Before::History(steps) => Some(steps.to_vec()),
            Before::Never | Before::Text(_) | Before::Lost => None,
        },
        lost: false,
    };
    // A text that is no YAML is approved as it is, and says nothing about a rule.
    let Some(now) = Document::read(text, &predicates)? else {
        return Ok(carried);
    };
    let has_section = now.kind == Kind::Section;
    let known = match before {
        Before::Never if !has_section => return Ok(carried),
        Before::Never => Some(History::none()),
        Before::History(steps) => History::read(steps, &predicates).ok(),
        Before::Text(text) => Document::read(text, &predicates)
            .ok()
            .flatten()
            .map(Document::approved),
        Before::Lost => None,
    };
    let lost = known.is_none();
    let known = known.unwrap_or_else(|| History::before_the_section(&now.stated.settings));
    // Two machines need not agree on the time, and a step always lies after the one it follows.
    let at = known
        .steps
        .last()
        .map_or(at, |(last, _)| at.max(*last + TimeDelta::nanoseconds(1)));
    let step = changed(known.latest(), &now.stated.settings, at, |rule| {
        now.stated.written.contains(&rule)
    });
    if step.is_none() && !has_section && carried.steps.is_none() {
        return Ok(carried);
    }
    let mut steps = match before {
        Before::History(steps) if !lost => steps.to_vec(),
        _ => known.to_steps(),
    };
    steps.extend(step);
    Ok(NextHistory {
        steps: Some(steps),
        lost,
    })
}

/// Whether the history of `approval` reads; `Err` says what is wrong with it.
pub fn check_history(approval: &PolicyApproval) -> Result<(), String> {
    let Some(steps) = &approval.history else {
        return Ok(());
    };
    let read = History::read(steps, &Predicates::on_demand())?;
    // A step of a day to come would spare every record written until then; machines need not agree on the time, by less
    // than a day.
    let latest = Utc::now() + TimeDelta::days(1);
    match read.steps.iter().position(|(at, _)| *at > latest) {
        Some(index) => Err(format!(
            "step {} of `history`: `at` ({}) is more than a day ahead of now",
            index + 1,
            steps[index].at
        )),
        None => Ok(()),
    }
}

impl Document {
    /// The history of an approval of this text that kept none.
    fn approved(self) -> History {
        let settings = self.stated.settings;
        match self.kind {
            Kind::Section => History::before_the_section(&settings),
            Kind::OldKeys { rounds_since } => History::of_old_keys(settings, rounds_since),
            Kind::Neither => History::from_the_beginning(settings),
        }
    }
}
