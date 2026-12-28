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
//! # Who may switch it on
//! A person, with `canon policy approve`. The approval of a brief never carries a policy that newly declares or changes
//! the key ([`held_key`]), and a delegated approval records no policy approval at all.

use std::cell::OnceCell;
use std::path::Path;

use canon_gate::Advisory;
use canon_model::{paths, AdvisoryMark, PassedRefusal};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli_error::CliError;
use crate::policy_approval::{approval_state, policy_digest, ApprovalState};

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

/// What one write may be let past, and what it was. The site of a process refusal hands it to [`Self::allow`]; a write
/// that lands takes [`Self::mark`] onto its record and then [`Self::say`]s it. A write that is refused in the end drops
/// it, so it answers as without the mode.
#[derive(Debug)]
pub struct Tolerance<'a> {
    /// `None` for a caller the mode does not reach.
    repo: Option<&'a Path>,
    /// Read when the first refusal asks.
    on: OnceCell<Option<On>>,
    passed: Vec<Passed>,
}

#[derive(Debug)]
struct Passed {
    code: &'static str,
    field: Option<String>,
    message: String,
    record: PassedRefusal,
}

impl<'a> Tolerance<'a> {
    /// The tolerance of a write in the repository at `repo`.
    pub fn of(repo: &'a Path) -> Self {
        Self {
            repo: Some(repo),
            on: OnceCell::new(),
            passed: Vec::new(),
        }
    }

    /// Lets nothing through: for a check that is not a write (`canon briefs check`).
    pub fn none() -> Self {
        Self {
            repo: None,
            on: OnceCell::new(),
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
        let record = PassedRefusal {
            code: code.to_string(),
            reason: refusal.reason_name().map(ToString::to_string),
            subject: subject.to_string(),
        };
        // The refusal's own words, less the end that is not true of a warning.
        let text = refusal.message().replace("; nothing was written", "");
        let message = match crate::cli_error::hint_text(&refusal) {
            Some(hint) => format!("{text}; {hint}"),
            None => text,
        };
        if self
            .passed
            .iter()
            .any(|passed| passed.record == record && passed.message == message)
        {
            return Ok(());
        }
        self.passed.push(Passed {
            code,
            field: refusal.field_pointer().map(ToString::to_string),
            message,
            record,
        });
        Ok(())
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

    /// The note for a record written past every refusal let through; `None` when nothing was.
    pub fn mark(&self) -> Option<AdvisoryMark> {
        self.mark_where(|_| true)
    }

    /// [`Self::mark`] with only the refusals `about` picks: one record of a batch.
    pub fn mark_where(&self, about: impl Fn(&PassedRefusal) -> bool) -> Option<AdvisoryMark> {
        let on = self.on.get()?.as_ref()?;
        let mut passed: Vec<PassedRefusal> = Vec::new();
        for record in self.passed.iter().map(|passed| &passed.record) {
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
        let Some(on) = self.on.get().and_then(Option::as_ref) else {
            return;
        };
        for passed in &self.passed {
            crate::json_out::warn_at(
                passed.code,
                passed.field.as_deref(),
                format!(
                    "{command}: advisory mode until {}: {}",
                    on.until, passed.message
                ),
            );
        }
    }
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

    /// Every code the mode lets through is said as a warning, so it is in both registries.
    #[test]
    fn every_softened_code_is_registered_as_an_error_and_as_a_warning() {
        for code in SOFTENED {
            assert!(crate::cli_error::code_info(code).is_some(), "{code}");
            assert!(crate::cli_error::warning_info(code).is_some(), "{code}");
        }
    }
}
