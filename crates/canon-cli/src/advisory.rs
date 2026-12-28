//! Advisory mode (0.62): the approved policy says that process checks only warn, until a date.
//!
//! ```yaml
//! advisory:
//!   until: 2027-01-15
//!   reason: "dogfooding: record and report"
//! ```
//!
//! # When it is on
//! [`mode`] is the one place that decides it, from the policy, its approval and the time: the policy in force is the
//! approved one, `until` is at most [`MAX_DAYS`] days after the day of that approval, and today (UTC) is not past
//! `until`. Everything else is off, an approval that does not read included, and off answers as if the key were not there.
//!
//! # What it softens
//! Only a process problem: a true record with a step missing. A record that is false or unreadable, and a writer without
//! the right, are refused as ever. Both kinds of hold are closed by default:
//!
//! - `canon gate check` moves the violations marked with [`canon_gate::Violation::process`] to its warnings;
//! - a write passes a refusal to [`Tolerance::allow`] at the sites that are process, and only a code of [`SOFTENED`] is
//!   let through.
//!
//! What a write was let past is said as a warning with the refusal's own code and stands on the record
//! ([`canon_model::AdvisoryMark`]).
//!
//! # The level of the rule
//! A refusal of a lint rule goes to [`Tolerance::judge`], which asks the policy for the level first: only `error` refuses, and
//! only there does the mode matter. A write let past at `warn` is said too, and carries no mark: the approved policy says why.
//!
//! # Who may switch it on
//! A person, with `canon policy approve`. The approval of a brief never carries a policy that newly declares or changes
//! the key ([`held_key`]), and a delegated approval records no policy approval at all.

use std::cell::OnceCell;
use std::path::Path;
use std::sync::LazyLock;

use canon_gate::lint::{At, Level, LintPolicy, Outcome, RuleId};
use canon_gate::{Advisory, PolicyDiagnostic, PolicyResolution};
use canon_model::{paths, AdvisoryMark, PassedRefusal};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli_error::CliError;
use crate::policy_approval::{
    approval_state, policy_digest, problems_text, unreadable_refusal, ApprovalState,
};

/// The policy's key.
pub const KEY: &str = "advisory";

/// How many days after the day of the policy's approval `until` may lie.
pub const MAX_DAYS: i64 = 30;

/// How many days before `until` the mode starts to say what blocks after it.
pub const NOTICE_DAYS: i64 = 7;

/// The refusals the mode may let a write past, each also a registered warning. A code outside this list is refused even
/// where a site asks for it; a code that also covers integrity or authority is softened only at the sites that ask.
const SOFTENED: [&str; 13] = [
    warning("BRIEF_APPROVAL_REQUIRED"),
    warning("BRIEF_APPROVAL_STALE"),
    warning("EVIDENCE_STALE"),
    warning("REVIEW_ROUND_CONFLICT"),
    warning("SCENARIO_CONFLICT"),
    warning("SUBJECT_APPROVAL_REQUIRED"),
    warning("SUBJECT_INVALID"),
    warning("TASK_EVIDENCE_REQUIRED"),
    warning("WORKFLOW_EVIDENCE_INVALID"),
    warning("WORKFLOW_HANDOFF_REQUIRED"),
    warning("WORKFLOW_REQUIRED"),
    warning("WORKFLOW_SCALE_REQUIRED"),
    warning("WORKFLOW_STEP_CONFLICT"),
];

/// Names a code said as a warning, for the audit that reads the warning sites out of the sources.
pub(crate) const fn warning(code: &'static str) -> &'static str {
    code
}

/// The mode as the policy, its approval and the time make it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// The policy has no `advisory:` (or there is no readable policy).
    Absent,
    /// The policy has the key and it has no effect now.
    Off {
        /// Why, as the end of "advisory mode is off: …".
        why: String,
    },
    On(On),
}

/// Advisory mode, switched on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct On {
    /// The last day of the mode, in UTC.
    pub until: NaiveDate,
    pub reason: String,
    /// The digest of the approved policy that declares it.
    pub policy: String,
}

impl On {
    /// Whether the mode is in its last days at `now`.
    pub fn is_ending(&self, now: DateTime<Utc>) -> bool {
        (self.until - now.date_naive()).num_days() <= NOTICE_DAYS
    }

    /// In the last days of the mode, what blocks from the day after it: `lines`, the process problems that stand at `now`.
    pub fn ending(
        &self,
        now: DateTime<Utc>,
        lines: impl IntoIterator<Item = String>,
    ) -> Option<Ending> {
        self.is_ending(now).then(|| {
            let items: Vec<String> = lines.into_iter().collect();
            Ending {
                from: self.until.succ_opt().unwrap_or(self.until).to_string(),
                count: items.len(),
                items,
            }
        })
    }
}

/// What starts to block when advisory mode ends, said from [`NOTICE_DAYS`] days before, so that nobody meets it all at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ending {
    /// The first day the process checks block again (`YYYY-MM-DD`, UTC).
    pub from: String,
    pub count: usize,
    /// Each process problem that stands now, as `canon gate check` writes a violation.
    pub items: Vec<String>,
}

impl Ending {
    /// The line that leads the list.
    pub fn line(&self) -> String {
        if self.count == 0 {
            format!("advisory mode ends soon: nothing blocks from {}", self.from)
        } else {
            format!(
                "advisory mode ends soon: {} thing(s) block from {}:",
                self.count, self.from
            )
        }
    }
}

/// Whether advisory mode is on for the repository at `repo` at `now` (module doc).
pub fn mode(repo: &Path, now: DateTime<Utc>) -> Mode {
    let Ok(raw) = canon_store::eio::read_to_string(repo.join(paths::POLICY_FILE)) else {
        return Mode::Absent;
    };
    // The common policy, without the key, is not parsed for it.
    if !raw.contains(KEY) {
        return Mode::Absent;
    }
    let Some(section) = canon_gate::advisory_in(&raw) else {
        return Mode::Absent;
    };
    let off = |why: String| Mode::Off { why };
    let section = match section {
        Ok(section) => section,
        Err(detail) => return off(format!("`{KEY}` is malformed ({detail})")),
    };
    let approval = match approval_state(repo) {
        ApprovalState::NoPolicy => return Mode::Absent,
        ApprovalState::Unapproved => return off("the policy is not approved".to_string()),
        ApprovalState::Changed { .. } => {
            return off("the policy changed since its approval".to_string())
        }
        ApprovalState::Unreadable { .. } => {
            return off("the approval of the policy cannot be read".to_string())
        }
        ApprovalState::Approved(approval) => approval,
    };
    // The bytes judged above are the approved ones, not a policy written between the two reads.
    if policy_digest(raw.as_bytes()) != approval.policy_digest {
        return off("the policy changed since its approval".to_string());
    }
    let Ok(approved_at) = DateTime::parse_from_rfc3339(&approval.approved_at) else {
        return off("the approval of the policy has no readable time".to_string());
    };
    match in_effect(
        &section,
        approved_at.with_timezone(&Utc).date_naive(),
        now.date_naive(),
    ) {
        Ok(()) => Mode::On(On {
            until: section.until,
            reason: section.reason,
            policy: approval.policy_digest,
        }),
        Err(why) => off(why),
    }
}

/// Whether `section`, approved on the day `approved`, has effect on the day `today` (both UTC); `Err` says why not.
fn in_effect(section: &Advisory, approved: NaiveDate, today: NaiveDate) -> Result<(), String> {
    if approved > today {
        return Err(format!(
            "the approval of the policy is dated {approved}, which is still to come"
        ));
    }
    if section.until > latest(approved) {
        return Err(format!(
            "`until` ({}) is more than {MAX_DAYS} days after the approval of the policy ({approved})",
            section.until
        ));
    }
    if today > section.until {
        return Err(format!("it ended on {}", section.until));
    }
    Ok(())
}

/// The latest `until` an approval given on `day` carries.
fn latest(day: NaiveDate) -> NaiveDate {
    day.checked_add_signed(Duration::days(MAX_DAYS))
        .unwrap_or(NaiveDate::MAX)
}

/// What stops an approval of the policy text `raw` on the day `today`: a malformed section, or a date the mode could not
/// last to. A date already past is accepted: it switches nothing on.
pub fn unapprovable(raw: &str, today: NaiveDate) -> Option<String> {
    match canon_gate::advisory_in(raw)? {
        Err(detail) => Some(detail),
        Ok(section) => (section.until > latest(today)).then(|| {
            format!(
                "`until` ({}) is more than {MAX_DAYS} days ahead; the latest date an approval today can carry is {}",
                section.until,
                latest(today)
            )
        }),
    }
}

/// [`KEY`] when the approval of a brief must not carry the policy with it: the policy declares `advisory` and the last
/// approved policy did not, said something else, or cannot be found. Dropping the key only makes checks block again, so
/// it holds nothing. The shape of [`crate::delegation::held_keys`].
pub fn held_key(repo: &Path) -> Option<&'static str> {
    let raw = canon_store::eio::read_to_string(repo.join(paths::POLICY_FILE)).ok()?;
    let now = declared_in(&raw)?;
    let held = match approval_state(repo) {
        ApprovalState::NoPolicy | ApprovalState::Approved(_) => false,
        ApprovalState::Unapproved | ApprovalState::Unreadable { .. } => true,
        ApprovalState::Changed { approval, .. } => {
            crate::code_scopes::approved_bytes(repo, &approval.policy_digest)
                .and_then(|before| declared_in(&before))
                != Some(now)
        }
    };
    held.then_some(KEY)
}

/// What the policy text `raw` writes under the key, well formed or not.
fn declared_in(raw: &str) -> Option<serde_yaml::Value> {
    serde_yaml::from_str::<serde_yaml::Value>(raw)
        .ok()?
        .get(KEY)
        .cloned()
}

/// Advisory mode as `canon status` reports it, for a policy that has the key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdvisoryState {
    pub on: bool,
    /// The last day of the mode (`YYYY-MM-DD`, UTC), while it is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// The policy's reason, while the mode is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Why the mode is off although the policy has the key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off_because: Option<String>,
    /// In the last days of the mode: what blocks from the day after it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ending: Option<Ending>,
}

impl AdvisoryState {
    /// `None` for a policy without the key.
    pub fn of(mode: &Mode) -> Option<Self> {
        match mode {
            Mode::Absent => None,
            Mode::Off { why } => Some(Self {
                on: false,
                until: None,
                reason: None,
                off_because: Some(why.clone()),
                ending: None,
            }),
            Mode::On(on) => Some(Self {
                on: true,
                until: Some(on.until.to_string()),
                reason: Some(on.reason.clone()),
                off_because: None,
                ending: None,
            }),
        }
    }

    /// The one line a person reads.
    pub fn line(&self) -> String {
        match (&self.until, &self.reason, &self.off_because) {
            (Some(until), Some(reason), _) => {
                format!("advisory mode: on until {until} (UTC) — {reason}")
            }
            (.., Some(why)) => format!("advisory mode: off — {why}"),
            _ => "advisory mode: off".to_string(),
        }
    }
}

/// What one write may be let past, and what it was. The site of a process refusal hands it to [`Self::judge`]; a write
/// that lands takes [`Self::mark`] onto its record and then [`Self::say`]s it. A write that is refused in the end drops
/// it, so it answers as without the mode.
#[derive(Debug)]
pub struct Tolerance<'a> {
    /// `None` for a caller the mode does not reach.
    repo: Option<&'a Path>,
    /// Where the policy that gives the levels is; `None` for [`Self::none`].
    levels: Option<&'a Path>,
    /// Read when the first refusal asks.
    on: OnceCell<Option<On>>,
    /// As `on`; `Err` when no level can be told.
    lint: OnceCell<Result<LintPolicy, CliError>>,
    passed: Vec<Passed>,
}

#[derive(Debug)]
struct Passed {
    code: &'static str,
    field: Option<String>,
    message: String,
    record: PassedRefusal,
    /// Let through by the mode, and not by the level of the rule.
    by_mode: bool,
}

impl<'a> Tolerance<'a> {
    /// The tolerance of a write in the repository at `repo`.
    pub fn of(repo: &'a Path) -> Self {
        Self {
            repo: Some(repo),
            levels: Some(repo),
            on: OnceCell::new(),
            lint: OnceCell::new(),
            passed: Vec::new(),
        }
    }

    /// The tolerance of a check that is not a write (`canon briefs check`): it answers by the level of each rule and never by
    /// the mode, which only lets a write land.
    pub fn levels_only(repo: &'a Path) -> Self {
        Self {
            repo: None,
            ..Self::of(repo)
        }
    }

    /// Lets nothing through: for a check that is not a write (`canon briefs check`).
    pub fn none() -> Self {
        Self {
            repo: None,
            levels: None,
            on: OnceCell::new(),
            lint: OnceCell::new(),
            passed: Vec::new(),
        }
    }

    /// The mode, when it is on.
    pub fn on(&self) -> Option<&On> {
        self.on
            .get_or_init(|| match mode(self.repo?, Utc::now()) {
                Mode::On(on) => Some(on),
                Mode::Absent | Mode::Off { .. } => None,
            })
            .as_ref()
    }

    /// Lets a process refusal about `subject` through under advisory mode; hands it back otherwise. Called only where the
    /// refusal is a missing process step.
    pub fn allow(&mut self, refusal: CliError, subject: &str) -> Result<(), CliError> {
        let Some(code) = SOFTENED.into_iter().find(|code| *code == refusal.code()) else {
            return Err(refusal);
        };
        if self.on().is_none() {
            return Err(refusal);
        }
        self.pass(code, &refusal, subject, true);
        Ok(())
    }

    /// Answers a refusal of the lint rule `rule` about `subject` by the level of the rule: at `error` it is handed back,
    /// unless advisory mode lets it through; at `warn` it is let through and said; below, it is let through in silence.
    /// `at` says when what it judges was written: [`At::Now`] for the write itself, the time of the record for one that was
    /// there. A record that is false or does not read, and a writer without the right, never come here.
    ///
    /// Where the level cannot be told, because the approval or the `lint` section does not read, that is the refusal.
    pub fn judge(
        &mut self,
        rule: RuleId,
        at: At,
        refusal: CliError,
        subject: &str,
    ) -> Result<(), CliError> {
        let level = match self.lint() {
            None => Level::Error,
            Some(Err(unreadable)) => return Err(unreadable.clone()),
            // The caller found it broken; what is asked is at which level.
            Some(Ok(lint)) => match lint.judge(rule, at, |_| true) {
                Outcome::Broken(level) => level,
                Outcome::Clear | Outcome::Spared => Level::Off,
            },
        };
        if level < Level::Warn {
            return Ok(());
        }
        let by_mode = level.blocks();
        if by_mode && self.on().is_none() {
            return Err(refusal);
        }
        // A code nobody could look up as a warning is not said as one.
        let Some(warning) = crate::cli_error::warning_info(refusal.code()) else {
            return Err(refusal);
        };
        self.pass(warning.code, &refusal, subject, by_mode);
        Ok(())
    }

    /// The rules that give the levels; without a policy to read, their defaults. `Err` when no level can be told.
    pub fn levels(&self) -> Result<&LintPolicy, CliError> {
        static DEFAULTS: LazyLock<LintPolicy> = LazyLock::new(LintPolicy::default);
        match self.lint() {
            None => Ok(&DEFAULTS),
            Some(Ok(lint)) => Ok(lint),
            Some(Err(unreadable)) => Err(unreadable.clone()),
        }
    }

    /// Whether [`Self::judge`] would hand back a refusal of `rule` by what is written now: for a write that sorts what it is
    /// refused before it words it.
    pub fn refuses(&self, rule: RuleId) -> Result<bool, CliError> {
        Ok(self.levels()?.now(rule).level.blocks() && self.on().is_none())
    }

    /// The rules of the policy; `None` for a caller without one, `Err` when their levels cannot be told.
    fn lint(&self) -> Option<&Result<LintPolicy, CliError>> {
        let repo = self.levels?;
        Some(self.lint.get_or_init(|| levels(repo)))
    }

    /// Notes that `refusal` was let through.
    fn pass(&mut self, code: &'static str, refusal: &CliError, subject: &str, by_mode: bool) {
        let record = PassedRefusal {
            code: code.to_string(),
            reason: refusal.reason_name().map(ToString::to_string),
            subject: subject.to_string(),
        };
        // The refusal's own words, less the end that is not true of a warning.
        let text = refusal.message().replace("; nothing was written", "");
        let message = match crate::cli_error::hint_text(refusal) {
            Some(hint) => format!("{text}; {hint}"),
            None => text,
        };
        if self
            .passed
            .iter()
            .any(|passed| passed.record == record && passed.message == message)
        {
            return;
        }
        self.passed.push(Passed {
            code,
            field: refusal.field_pointer().map(ToString::to_string),
            message,
            record,
            by_mode,
        });
    }

    /// Runs `check` and puts what it lets through in the words of `spell`: for a check whose refusals name the arguments of
    /// another command.
    pub fn spelled<T>(
        &mut self,
        spell: impl Fn(&str) -> String,
        check: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let before = self.passed.len();
        let answer = check(self);
        for passed in &mut self.passed[before..] {
            passed.message = spell(&passed.message);
        }
        answer
    }

    /// The note for a record written past every refusal the mode let through; `None` when it let none.
    pub fn mark(&self) -> Option<AdvisoryMark> {
        self.mark_where(|_| true)
    }

    /// [`Self::mark`] with only the refusals `about` picks: one record of a batch.
    pub fn mark_where(&self, about: impl Fn(&PassedRefusal) -> bool) -> Option<AdvisoryMark> {
        let on = self.on.get()?.as_ref()?;
        let mut passed: Vec<PassedRefusal> = Vec::new();
        let by_mode = self.passed.iter().filter(|passed| passed.by_mode);
        for record in by_mode.map(|passed| &passed.record) {
            if about(record) && !passed.contains(record) {
                passed.push(record.clone());
            }
        }
        (!passed.is_empty()).then(|| AdvisoryMark {
            until: on.until.to_string(),
            policy: on.policy.clone(),
            passed,
        })
    }

    /// Warns each refusal `command` was let past, once the write is made.
    pub fn say(&self, command: &str) {
        let on = self.on.get().and_then(Option::as_ref);
        for passed in &self.passed {
            let why = match on {
                Some(on) if passed.by_mode => format!("advisory mode until {}: ", on.until),
                _ => String::new(),
            };
            crate::json_out::warn_at(
                passed.code,
                passed.field.as_deref(),
                format!("{command}: {why}{}", passed.message),
            );
        }
    }
}

/// The rules of the policy under `repo`, or the refusal of a write that needs a level nobody can tell. A policy that is wrong
/// elsewhere and has no `lint` section sets no level, so its rules have their defaults.
fn levels(repo: &Path) -> Result<LintPolicy, CliError> {
    if let ApprovalState::Unreadable { detail } = approval_state(repo) {
        let command = crate::call::get().map_or_else(
            || "this command".to_string(),
            |call| format!("canon {}", call.operation.replace('.', " ")),
        );
        return Err(unreadable_refusal(&detail, &command));
    }
    let policy = PolicyResolution::resolve(repo, &canon_policy::SchemaRegistry::load());
    let malformed = policy
        .diagnostics
        .iter()
        .find_map(|diagnostic| match diagnostic {
            PolicyDiagnostic::Malformed { detail, .. } => Some(detail.clone()),
            _ => None,
        })
        .filter(|_| may_set_levels(repo));
    let wrong = malformed.or_else(|| {
        let problems = policy.lint.problems();
        (!problems.is_empty()).then(|| problems_text(problems))
    });
    match wrong {
        None => Ok(policy.lint),
        Some(detail) => Err(unsound(&detail)),
    }
}

/// Whether the policy under `repo`, which does not read as one, has a `lint` section, or may have one.
fn may_set_levels(repo: &Path) -> bool {
    let Ok(text) = canon_store::eio::read_to_string(repo.join(paths::POLICY_FILE)) else {
        return true;
    };
    serde_yaml::from_str::<serde_yaml::Value>(&text).map_or_else(
        |_| text.contains("lint"),
        |policy| policy.get("lint").is_some(),
    )
}

/// The refusal over a policy that is wrong in `detail`, where a level or an option of a lint rule is needed.
pub(crate) fn unsound(detail: &str) -> CliError {
    crate::cli_error::refused(
        "CONFIG_INVALID",
        format!(
            "{} is wrong, so the level of a lint rule cannot be told and nothing was written: {detail}",
            paths::POLICY_FILE
        ),
    )
    .reason("POLICY")
    .hint(atip::Hint::text(format!(
        "fix what the message names{}, then run the command again",
        crate::served::within(paths::POLICY_FILE)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn section(until: &str) -> Advisory {
        Advisory {
            until: day(until),
            reason: "why".to_string(),
        }
    }

    /// gate.advisory.03 and .05: the mode lasts through the day `until` and never past 30 days from the approval's day.
    #[test]
    fn gate_advisory_05_the_mode_lasts_through_until_and_at_most_thirty_days_after_the_approval() {
        let approved = day("2027-01-01");
        in_effect(&section("2027-01-31"), approved, day("2027-01-31")).unwrap();
        in_effect(&section("2027-01-31"), approved, day("2027-02-01")).unwrap_err();
        in_effect(&section("2027-02-01"), approved, day("2027-01-01")).unwrap_err();
        in_effect(&section("2027-01-01"), approved, approved).unwrap();
        // An approval of a day to come would stretch the limit.
        in_effect(&section("2027-01-20"), day("2027-01-10"), day("2027-01-09")).unwrap_err();
    }

    #[test]
    fn gate_advisory_04_an_approval_takes_no_malformed_section_and_no_date_past_the_limit() {
        let today = day("2027-01-01");
        let policy = |until: &str| format!("advisory: {{ until: {until}, reason: why }}\n");
        assert_eq!(unapprovable("spec_coverage: {}\n", today), None);
        assert_eq!(unapprovable(&policy("2027-01-31"), today), None);
        assert_eq!(unapprovable(&policy("2026-12-31"), today), None);
        assert!(unapprovable(&policy("2027-02-01"), today).is_some());
        assert!(unapprovable(&policy("soon"), today).is_some());
        assert!(unapprovable("advisory: { until: 2027-01-31, reason: \" \" }\n", today).is_some());
    }

    /// gate.advisory.24: the notice starts seven days before `until` and names the day after it.
    #[test]
    fn gate_advisory_24_the_notice_starts_seven_days_before_the_end() {
        let on = On {
            until: day("2027-01-15"),
            reason: "why".to_string(),
            policy: "sha256:00".to_string(),
        };
        let at = |date: &str| day(date).and_hms_opt(23, 0, 0).unwrap().and_utc();
        let lines = || ["a", "b"].map(str::to_string);
        assert_eq!(on.ending(at("2027-01-07"), lines()), None);
        for date in ["2027-01-08", "2027-01-15"] {
            let ending = on.ending(at(date), lines()).unwrap();
            assert_eq!(
                (ending.from.as_str(), ending.count, ending.items.len()),
                ("2027-01-16", 2, 2),
                "{date}"
            );
        }
    }

    /// A repository with `policy`, approved now.
    fn repo(policy: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(paths::CANON_DIR)).unwrap();
        std::fs::write(dir.path().join(paths::POLICY_FILE), policy).unwrap();
        crate::policy_approval::record(dir.path(), "owner", None, None).unwrap();
        dir
    }

    fn refusal() -> CliError {
        crate::cli_error::refused("EVIDENCE_STALE", "stale; nothing was written")
    }

    /// Whether the write lands, whether it says something and whether its record is marked.
    fn answer(tolerance: &mut Tolerance<'_>, at: At) -> (bool, usize, bool) {
        let lands = tolerance
            .judge(RuleId::EVIDENCE_STEPS, at, refusal(), "world.demo.01")
            .is_ok();
        (lands, tolerance.passed.len(), tolerance.mark().is_some())
    }

    #[test]
    fn a_write_answers_by_the_level_of_its_rule_and_the_mode_lifts_only_error() {
        let until = Utc::now().date_naive() + Duration::days(5);
        let advisory = format!("advisory: {{ until: {until}, reason: why }}\n");
        for (level, plain, in_mode) in [
            ("off", (true, 0, false), (true, 0, false)),
            ("hint", (true, 0, false), (true, 0, false)),
            ("info", (true, 0, false), (true, 0, false)),
            ("warn", (true, 1, false), (true, 1, false)),
            ("error", (false, 0, false), (true, 1, true)),
        ] {
            let lint = format!("lint: {{ rules: {{ evidence-steps: {level} }} }}\n");
            let without = repo(&lint);
            let with = repo(&format!("{advisory}{lint}"));
            assert_eq!(
                answer(&mut Tolerance::of(without.path()), At::Now),
                plain,
                "{level}"
            );
            assert_eq!(
                answer(&mut Tolerance::of(with.path()), At::Now),
                in_mode,
                "{level}"
            );
            // A check that is no write knows the level and not the mode.
            assert_eq!(
                answer(&mut Tolerance::levels_only(with.path()), At::Now),
                plain,
                "{level}"
            );
        }
        // Without a policy the rule has its default.
        let none = tempfile::tempdir().unwrap();
        assert!(!answer(&mut Tolerance::of(none.path()), At::Now).0);
    }

    #[test]
    fn a_write_judges_an_earlier_record_by_what_was_approved_then() {
        let dir = repo("lint: { rules: { ci-run: error } }\n");
        let mut tolerance = Tolerance::of(dir.path());
        let mut judge = |at| tolerance.judge(RuleId::CI_RUN, at, refusal(), "world.demo.01");
        judge(At::Record(Utc::now() - Duration::days(1))).unwrap();
        judge(At::Now).unwrap_err();
    }

    /// policy.lint.10: where no level can be told the write is refused for that, at whatever level the rule may be.
    #[test]
    fn policy_lint_10_a_write_is_refused_when_the_level_cannot_be_told() {
        let judged = |dir: &tempfile::TempDir| {
            let refused = Tolerance::of(dir.path())
                .judge(RuleId::EVIDENCE_STEPS, At::Now, refusal(), "world.demo.01")
                .unwrap_err();
            refused.code().to_string()
        };
        let dir = repo("lint: { rules: { evidence-steps: warn } }\n");
        let file = dir.path().join(paths::POLICY_APPROVAL_FILE);
        let approval = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, approval.replace("evidence-steps", "no-such-rule")).unwrap();
        assert_eq!(judged(&dir), "POLICY_APPROVAL_CORRUPT");

        for wrong in ["lint: { rules: { evidence-steps: loud } }\n", "lint: [::"] {
            let dir = repo("lint: {}\n");
            std::fs::write(dir.path().join(paths::POLICY_FILE), wrong).unwrap();
            assert_eq!(judged(&dir), "CONFIG_INVALID", "{wrong}");
        }

        // Wrong elsewhere: only a policy with the section may have said another level than the default.
        let elsewhere = "staleness: { max_commits_behind: lots }\n";
        for (policy, code) in [
            (elsewhere.to_string(), refusal().code()),
            (format!("{elsewhere}lint: {{}}\n"), "CONFIG_INVALID"),
        ] {
            let dir = repo("lint: {}\n");
            std::fs::write(dir.path().join(paths::POLICY_FILE), &policy).unwrap();
            assert_eq!(judged(&dir), code, "{policy}");
        }
    }

    /// The files that hand a refusal to [`Tolerance::judge`], how often, and the codes they hand it.
    const JUDGED: [(&str, usize, &[&str]); 6] = [
        (
            "evidence/briefs.rs",
            1,
            &["BRIEF_APPROVAL_REQUIRED", "BRIEF_APPROVAL_STALE"],
        ),
        ("gate/task.rs", 1, &["TASK_EVIDENCE_REQUIRED"]),
        ("round_cap.rs", 1, &["REVIEW_ROUND_CONFLICT"]),
        ("scenario_state.rs", 1, &["SCENARIO_CONFLICT"]),
        (
            "workflow/record.rs",
            3,
            &[
                "WORKFLOW_REQUIRED",
                "WORKFLOW_SCALE_REQUIRED",
                "WORKFLOW_STEP_CONFLICT",
            ],
        ),
        (
            "workflow/write.rs",
            4,
            &[
                "WORKFLOW_EVIDENCE_INVALID",
                "WORKFLOW_HANDOFF_REQUIRED",
                "WORKFLOW_STEP_CONFLICT",
            ],
        ),
    ];

    /// The `.rs` files under `dir`.
    fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                out.push(path);
            }
        }
    }

    /// `judge` says a refusal it lets past as a warning, and refuses one whose code is no warning whatever the level. So each
    /// code a site hands it is in both registries, and a new site is counted here with its codes.
    #[test]
    fn every_code_handed_to_judge_is_registered_as_an_error_and_as_a_warning() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&src, &mut files);
        let mut found: Vec<(String, usize)> = files
            .iter()
            .filter(|path| !path.ends_with("advisory.rs"))
            .filter_map(|path| {
                let text = std::fs::read_to_string(path).unwrap();
                let sites = text.matches("tolerance.judge(").count();
                let name = path.strip_prefix(&src).unwrap().to_string_lossy();
                (sites > 0).then(|| (name.replace(std::path::MAIN_SEPARATOR, "/"), sites))
            })
            .collect();
        found.sort();
        let listed: Vec<(String, usize)> = JUDGED
            .iter()
            .map(|(file, sites, _)| ((*file).to_string(), *sites))
            .collect();
        assert_eq!(found, listed, "name each site and its codes in JUDGED");
        for code in JUDGED.iter().flat_map(|(.., codes)| *codes) {
            assert!(crate::cli_error::code_info(code).is_some(), "{code}");
            assert!(crate::cli_error::warning_info(code).is_some(), "{code}");
        }
    }
}
