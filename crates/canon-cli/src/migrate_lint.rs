//! The stage of `canon migrate` that moves the keys which set the lint rules before 0.73 (`reviews`, `staleness`,
//! `test_targets`, `spec_coverage`, `experimental.evidence_binding`) into the `lint` section of `.canon/policy.yaml`.
//!
//! It is a plan of its own, after every other stage, because a person has to approve it: the policy and its approval are
//! written in one operation of [`crate::op_journal`], so neither stands without the other. What the keys mean is read by
//! [`canon_gate::lint::moved`]; a key that does not read refuses the stage, and no value is guessed.
//!
//! The edit is textual. The lines of an old key, with the comments among them, go whole; every other byte stays. The
//! section carries the comments `canon init` writes for it. The result is refused unless it parses to exactly the policy
//! with the keys moved and asks every rule for the same.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use canon_gate::lint::{
    Before, Level, LintSection, Moved, OLD_KEYS, RULES, RuleId, Setting, moved, next_history,
};
use canon_model::files::approval::PolicyHistoryStep;
use canon_model::paths::{POLICY_APPROVAL_FILE, POLICY_FILE};
use chrono::{DateTime, SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::Serialize;
use serde_yaml::Value;

use crate::cli_error::{CliError, CliErrorExt as _, failed, refused};
use crate::lint_view::{OptionValue, RuleSince, setting_text};
use crate::migrate::{MigrateReport, RelayArgs, newline_of};
use crate::migrate_058b::Migrate058bReport;
use crate::migrate_pins;
use crate::op_journal::{
    OpJournal, OpTarget, execute_op, is_left, new_operation_id, reconcile_ops,
};
use crate::policy_approval::{
    ApprovalCall, ApprovalState, PolicyApprovalError, Start, approval_state, plan_approval_of,
    policy_digest, require_valid_text,
};
use crate::policy_level::{CASES_DOC, EVIDENCE_DOC, LEVELS_DOC, REVIEW_DOC, ROUNDS_DOC};
use crate::safety::{self, Effect, Mode};

/// The time of a step for what held from the beginning.
const BEGINNING: &str = "1970-01-01T00:00:00Z";

/// The first two lines of the comment `canon init` wrote above `reviews:`, which goes with the key; the second goes on
/// with command names that changed between releases.
const ROUNDS_ABOVE: [&str; 2] = [
    "# A change records at most this many review rounds in each stage (plan, code). A later round needs an",
    "# escalation to the human (`--escalation <ref>` on ",
];

/// What moving the old keys does to the policy.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PolicyMove {
    /// The keys that go.
    pub old_keys: Vec<&'static str>,
    /// The `lint` section that is written; absent when the old keys asked for nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lint: Option<String>,
    /// Each rule the section writes, as the old keys asked for it and as the section does.
    pub rules: Vec<MovedRule>,
    /// The one verdict that changes, when this policy meets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loosened: Option<&'static str>,
}

/// One rule before and after the move.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MovedRule {
    pub rule: &'static str,
    pub before: RuleSetting,
    pub after: RuleSetting,
    /// Since when it holds once the move is approved. `unapproved`: from that approval on, because the policy was edited
    /// after the approval before.
    pub since: RuleSince,
}

/// A level with every option of its rule.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct RuleSetting {
    pub level: Level,
    #[schemars(with = "BTreeMap<String, OptionValue>")]
    pub options: BTreeMap<String, serde_json::Value>,
}

impl std::fmt::Display for MovedRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = |setting: &RuleSetting| setting_text(setting.level, &setting.options);
        let since = match &self.since {
            RuleSince::Unapproved => "from this approval on".to_string(),
            since => since.to_string(),
        };
        write!(
            f,
            "{}: {} -> {}, {since}",
            self.rule,
            text(&self.before),
            text(&self.after)
        )
    }
}

/// A policy whose old keys can be moved.
struct Plan {
    /// The policy as it is.
    from: String,
    /// The policy with the section.
    to: String,
    change: PolicyMove,
}

/// Whether the policy under `repo` has a key that moves.
pub(crate) fn waits(repo: &Path) -> bool {
    canon_store::eio::read_to_string(repo.join(POLICY_FILE))
        .ok()
        .and_then(|text| serde_yaml::from_str::<Value>(&text).ok())
        .is_some_and(|policy| OLD_KEYS.iter().any(|key| policy.get(key).is_some()))
}

fn invalid(message: String, hint: &str) -> CliError {
    refused("CONFIG_INVALID", message)
        .reason("POLICY")
        .hint(atip::Hint::text(format!("{hint}; nothing was changed")))
}

fn of_approval(error: &PolicyApprovalError) -> CliError {
    invalid(
        error.to_string(),
        "fix .canon/policy.yaml where the message points, then run `canon migrate` again",
    )
}

/// What there is to move; `None` for a policy without an old key, no policy, and one that is no YAML, which the gate reports.
fn plan(repo: &Path) -> Result<Option<Plan>, CliError> {
    let from = match canon_store::eio::read_to_string(repo.join(POLICY_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(refused(
            crate::read_cause::policy_code(&e),
            format!("cannot read {POLICY_FILE}: {e}"),
        )
        .hint(atip::Hint::text(
            "make .canon/policy.yaml readable, then run `canon migrate` again; nothing was changed",
        ))),
    };
    let Ok(policy) = serde_yaml::from_str::<Value>(&from) else {
        return Ok(None);
    };
    let moved = match moved(&policy) {
        Ok(None) => return Ok(None),
        Ok(Some(moved)) => moved,
        Err(problems) => {
            let problems: Vec<String> = problems.iter().map(ToString::to_string).collect();
            return Err(invalid(
                format!(
                    "{POLICY_FILE} is not moved to `lint`, because an old key of it does not read: {}",
                    problems.join("; ")
                ),
                "correct the keys the message names in .canon/policy.yaml, then run `canon migrate` again",
            ));
        }
    };
    // an old key that says nothing is left beside the section all the same
    if policy.get("lint").is_some() {
        return Err(invalid(
            format!(
                "{POLICY_FILE} has a `lint` section beside {}, and which of them holds is not for canon to say",
                keys_text(&moved.old_keys)
            ),
            "move what still holds into `lint` by hand and delete the old keys, or delete `lint` and run `canon migrate` again",
        ));
    }
    if let ApprovalState::Unreadable { detail } = approval_state(repo) {
        return Err(refused(
            crate::read_cause::policy_approval_code_of_text(&detail),
            format!("{POLICY_APPROVAL_FILE} does not read, so what was approved before is not known: {detail}"),
        )
        .hint(atip::Hint::text(
            "restore .canon/policy.approval.json from git, then run `canon migrate` again; nothing was changed",
        )));
    }
    let (to, lint) = rewrite(&from, &policy, &moved)?;
    require_valid_text(&to)?;
    let now = Utc::now();
    let rules = rows(repo, &from, &to, &moved, now)?;
    Ok(Some(Plan {
        change: PolicyMove {
            loosened: loosened(&moved.lint),
            old_keys: moved.old_keys,
            lint,
            rules,
        },
        from,
        to,
    }))
}

fn keys_text(keys: &[&str]) -> String {
    keys.iter()
        .map(|key| format!("`{key}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A scenario whose subject no record carries was a violation wherever `spec_coverage.scope` was written with a rule that
/// needs the status of the subject. It now has the level of the strictest of these rules, and only `proof-level` could be
/// at `warn`.
fn loosened(lint: &LintSection) -> Option<&'static str> {
    let written = |rule: RuleId| lint.rules.get(rule.as_str());
    let warns = |value: &Value| {
        value.as_str().or_else(|| value.get("level")?.as_str()) == Some(Level::Warn.as_str())
    };
    let others = RULES
        .iter()
        .filter(|spec| spec.judges_corpus && spec.id != RuleId::PROOF_LEVEL)
        .any(|spec| written(spec.id).is_some());
    (written(RuleId::EVIDENCE_STEPS).is_some()
        && written(RuleId::PROOF_LEVEL).is_some_and(warns)
        && !others)
        .then_some(
            "one verdict changes: a scenario that names a subject without a record was a violation and becomes a warning, as `proof-level` is at `warn`",
        )
}

/// The rules of `moved`, each as `from` asks for it and as `to` does.
fn rows(
    repo: &Path,
    from: &str,
    to: &str,
    moved: &Moved,
    now: DateTime<Utc>,
) -> Result<Vec<MovedRule>, CliError> {
    let at = now.to_rfc3339_opts(SecondsFormat::AutoSi, true);
    let steps = next_history(to, Before::Text(from), now)
        .map_err(|problems| of_approval(&PolicyApprovalError::Lint(problems)))?
        .steps
        .unwrap_or_default();
    // What `from` asks for is in the steps before now, and a step of now is where `to` asks for something else.
    if steps.iter().any(|step| step.at == at) {
        return Err(failed(
            "INTERNAL",
            format!("the `lint` section made of {POLICY_FILE} does not ask for what the old keys do; nothing was changed"),
        )
        .hint(atip::Hint::text(
            "report it with the policy, and write the section by hand meanwhile",
        )));
    }
    let after = next_history(to, Before::Never, now)
        .map_err(|problems| of_approval(&PolicyApprovalError::Lint(problems)))?
        .steps
        .unwrap_or_default();
    let approval = plan_approval_of(
        repo,
        to.as_bytes(),
        Start::Migration { from },
        &ApprovalCall {
            by: "preview",
            note: None,
            approved_at: &at,
            relay: None,
            quoted_from: None,
            operation_id: "",
            idempotency_key: None,
        },
    )
    .map_err(|error| of_approval(&error))?
    .approval;
    let approved = approval.history.unwrap_or_default();
    Ok(RULES
        .iter()
        .map(|spec| spec.id)
        .filter(|rule| moved.lint.rules.contains_key(rule.as_str()))
        .map(|rule| MovedRule {
            rule: rule.as_str(),
            before: setting_after(&steps, rule),
            after: setting_after(&after, rule),
            since: match approved
                .iter()
                .rfind(|step| step.rules.contains_key(rule.as_str()))
            {
                Some(step) if step.at == at => RuleSince::Unapproved,
                Some(step) if step.at != BEGINNING => RuleSince::Approval {
                    at: step.at.clone(),
                },
                _ => RuleSince::Beginning,
            },
        })
        .collect())
}

/// What `rule` is after `steps`.
fn setting_after(steps: &[PolicyHistoryStep], rule: RuleId) -> RuleSetting {
    let last = steps
        .iter()
        .rev()
        .find_map(|step| step.rules.get(rule.as_str()));
    if let Some(Some(setting)) = last {
        RuleSetting {
            level: setting.level,
            options: setting.options.clone(),
        }
    } else {
        let Setting { level, options } = Setting::default_of(rule);
        RuleSetting {
            level,
            options: options.to_json(),
        }
    }
}

/// `text` with the old keys taken out and the section in the place of the first of them, and the section alone.
fn rewrite(
    text: &str,
    policy: &Value,
    moved: &Moved,
) -> Result<(String, Option<String>), CliError> {
    let nl = newline_of(text);
    let section = (moved.lint != LintSection::default()).then(|| section_text(&moved.lint));
    let out = edited(text, &moved.old_keys, section.as_deref(), nl);
    let mut wanted = policy.clone();
    if let Some(keys) = wanted.as_mapping_mut() {
        for key in &moved.old_keys {
            keys.remove(*key);
        }
        if section.is_some() {
            let lint = serde_yaml::to_value(&moved.lint)
                .map_err(|e| failed("INTERNAL", format!("the `lint` section: {e}")))?;
            keys.insert("lint".into(), lint);
        }
    }
    let same = out.as_deref().is_some_and(|out| {
        let read = serde_yaml::from_str::<Value>(out).unwrap_or_default();
        // A policy of old keys alone, which asked for nothing, leaves an empty text.
        read == wanted
            || read.is_null()
                && wanted
                    .as_mapping()
                    .is_some_and(serde_yaml::Mapping::is_empty)
    });
    match out {
        Some(out) if same => Ok((out, section)),
        _ => Err(invalid(
            format!(
                "{POLICY_FILE} is written in a way canon cannot edit without risk to its other keys. Delete {} and write this instead:\n{}",
                keys_text(&moved.old_keys),
                section.unwrap_or_default()
            ),
            "edit .canon/policy.yaml as the message says, then have a person approve it with `canon policy approve`",
        )),
    }
}

/// `None` when an old key does not start a line of its own.
fn edited(text: &str, keys: &[&str], section: Option<&str>, nl: &str) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let gone = keys
        .iter()
        .map(|key| {
            let mut span = span(&lines, key)?;
            if *key == "reviews" && inits_rounds_comment(&lines[..span.start]) {
                span.start -= ROUNDS_ABOVE.len();
            }
            Some(span)
        })
        .collect::<Option<Vec<_>>>()?;
    let first = gone.iter().map(|span| span.start).min()?;
    let is_gone = |at: usize| gone.iter().any(|span| span.contains(&at));
    let mut out = String::with_capacity(text.len() + section.map_or(0, str::len));
    for (at, line) in lines.iter().enumerate() {
        if at == first
            && let Some(section) = section
        {
            // As `canon init` has it: a bare `#` between the comment above and the one of the section.
            if at > 0 && lines[at - 1].starts_with('#') && lines[at - 1].trim_end() != "#" {
                out.push('#');
                out.push_str(nl);
            }
            for line in section.lines() {
                out.push_str(line);
                out.push_str(nl);
            }
        }
        if is_gone(at) {
            continue;
        }
        // The blank lines on both sides of what went become one.
        let blank = line.trim().is_empty();
        if blank && at > 0 && is_gone(at - 1) && (out.is_empty() || ends_blank(&out)) {
            continue;
        }
        out.push_str(line);
    }
    Some(out)
}

/// Whether `lines` end in the comment `canon init` wrote above `reviews:`.
fn inits_rounds_comment(lines: &[&str]) -> bool {
    lines.len() >= ROUNDS_ABOVE.len()
        && lines[lines.len() - ROUNDS_ABOVE.len()..]
            .iter()
            .zip(ROUNDS_ABOVE)
            .all(|(line, init)| line.starts_with(init))
}

fn ends_blank(text: &str) -> bool {
    text.lines()
        .next_back()
        .is_some_and(|line| line.trim().is_empty())
}

/// The lines of the top-level `key:`: its own, and every one up to the last that is indented below it.
fn span(lines: &[&str], key: &str) -> Option<Range<usize>> {
    let start = lines.iter().position(|line| {
        let quoted = |quote: char| {
            line.strip_prefix(quote)?
                .strip_prefix(key)?
                .strip_prefix(quote)
        };
        line.strip_prefix(key)
            .or_else(|| quoted('"'))
            .or_else(|| quoted('\''))
            .is_some_and(|rest| rest.starts_with(':'))
    })?;
    let mut end = start + 1;
    for (at, line) in lines.iter().enumerate().skip(start + 1) {
        if line.starts_with([' ', '\t']) && !line.trim().is_empty() {
            end = at + 1;
        } else if !line.trim().is_empty() && !line.starts_with('#') {
            break;
        }
    }
    Some(start..end)
}

/// The section as canon writes it: a rule a line, in the order of the table of rules, under the comments of `canon init`
/// where they say what is written.
fn section_text(lint: &LintSection) -> String {
    let mut out = format!("{LEVELS_DOC}lint:\n");
    if !lint.exclude_lanes.is_empty() {
        let lanes = lint.exclude_lanes.iter().map(String::as_str).collect();
        out.push_str(&format!("  exclude_lanes: {}\n", flow(&lanes)));
    }
    if !lint.rules.is_empty() {
        out.push_str("  rules:\n");
    }
    for rule in RULES.iter().map(|spec| spec.id) {
        if let Some(setting) = lint.rules.get(rule.as_str()) {
            if let Some(doc) = doc_of(lint, rule).filter(|doc| !out.contains(doc)) {
                out.push_str(doc);
            }
            out.push_str(&format!("    {}: {}\n", rule.as_str(), flow(setting)));
        }
    }
    out
}

/// The comment of `canon init` that stands above `rule`, when what it says holds of `lint`.
fn doc_of(lint: &LintSection, rule: RuleId) -> Option<&'static str> {
    match rule {
        RuleId::EVIDENCE_MISSING | RuleId::EVIDENCE_DIVERGENT => Some(EVIDENCE_DOC),
        RuleId::REVIEW_ROUNDS => Some(ROUNDS_DOC),
        RuleId::CASE_MISSING => {
            let cases = lint
                .rules
                .get(rule.as_str())?
                .get("options")?
                .get("cases")?;
            matches!(cases.as_sequence()?.as_slice(), [one] if one == "failure")
                .then_some(CASES_DOC)
        }
        RuleId::REVIEW_MISSING | RuleId::OPEN_BLOCKER | RuleId::BLOCKER_UNVERIFIED => lint
            .rules
            .contains_key(RuleId::OPEN_BLOCKER.as_str())
            .then_some(REVIEW_DOC),
        _ => None,
    }
}

/// `value` on one line.
fn flow(value: &Value) -> String {
    match value {
        Value::Sequence(items) => {
            let items: Vec<String> = items.iter().map(flow).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Mapping(keys) => {
            let keys: Vec<String> = keys
                .iter()
                .map(|(key, value)| format!("{}: {}", flow(key), flow(value)))
                .collect();
            format!("{{ {} }}", keys.join(", "))
        }
        Value::String(text) => {
            let plain = text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
                && serde_yaml::from_str::<Value>(text).is_ok_and(|read| read == *value);
            if plain {
                text.clone()
            } else {
                serde_json::to_string(text).unwrap_or_default()
            }
        }
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Null => "null".to_string(),
        Value::Tagged(tagged) => format!("{} {}", tagged.tag, flow(&tagged.value)),
    }
}

/// What a run says beside the move: the reviews from before 0.23 that do not count, and what it leaves as it is.
#[derive(Clone, Copy, Default)]
pub(crate) struct Beside<'a> {
    pub(crate) old_reviews: Option<&'a migrate_pins::Report>,
    pub(crate) left: &'a [String],
}

impl<'a> Beside<'a> {
    /// The lines of a preview, or of the run that acted.
    fn lines(self, preview: bool) -> impl Iterator<Item = String> + 'a {
        self.old_reviews
            .into_iter()
            .flat_map(move |report| report.lines(preview))
            .chain(self.left.iter().cloned())
    }
}

/// The stage, when the policy has an old key: `None` when there is nothing to move.
///
/// `beside` is what the run found that this stage changes none of: its answer says it, as every `canon migrate` does.
pub(crate) fn run(
    repo: &Path,
    mode: &Mode,
    relay: &RelayArgs,
    beside: Beside<'_>,
    json: bool,
) -> Option<u8> {
    match stage(repo, mode, relay, beside, json) {
        Ok(done) => done.then_some(0),
        Err(error) => Some(error.emit("canon migrate", json)),
    }
}

/// The stage on a server. Without `--approver` the policy waits: that is said in a warning and holds up nothing, so a
/// repository moves in and its records are laid out without a person.
pub(crate) fn run_served(repo: &Path, mode: &Mode, relay: &RelayArgs, json: bool) -> Option<u8> {
    if relay.approver.is_some() || matches!(mode, Mode::Commit(_)) || is_left(repo, "migrate") {
        return run(repo, mode, relay, Beside::default(), json);
    }
    let state = match plan(repo) {
        Ok(None) => return None,
        Ok(Some(plan)) => {
            let rules: Vec<String> = plan.change.rules.iter().map(ToString::to_string).collect();
            let loosened = plan
                .change
                .loosened
                .map_or_else(String::new, |line| format!(" ({line})"));
            format!(
                "{} of the policy move into `lint`, and a person has to approve that{loosened}: {}",
                keys_text(&plan.change.old_keys),
                rules.join("; ")
            )
        }
        Err(error) => format!(
            "the old keys of the policy cannot move into `lint` yet: {}",
            error.message()
        ),
    };
    crate::json_out::warn(
        "POLICY_MIGRATION_WAITS",
        format!(
            "{state}. Whoever runs the server shows this to that person, and with their answer runs `canon-server migrate --repository <owner/name> --approver <their name> --note \"<their own words>\" --relayed-via <the question tool> --relay-ref <source>`"
        ),
    );
    None
}

/// Whether there was anything to move.
fn stage(
    repo: &Path,
    mode: &Mode,
    relay_args: &RelayArgs,
    beside: Beside<'_>,
    json: bool,
) -> Result<bool, CliError> {
    // A run that stopped between the policy and its approval is finished by the next commit, which a preview names.
    let stopped = is_left(repo, "migrate");
    if matches!(mode, Mode::Commit(_)) {
        reconcile_ops(repo).map_err(crate::op_journal::OpJournalError::into_cli_error)?;
    }
    let Some(plan) = plan(repo)? else {
        if stopped {
            finish(repo, mode, beside, json)?;
        }
        return Ok(stopped);
    };
    let effects = vec![
        Effect::path("rewrite", POLICY_FILE).detail(format!(
            "{} move into `lint`",
            keys_text(&plan.change.old_keys)
        )),
        Effect::path("write", POLICY_APPROVAL_FILE).detail("the approval of the moved policy"),
    ];
    let reads = safety::Reads::new()
        .path(repo, POLICY_FILE)
        .path(repo, POLICY_APPROVAL_FILE)
        .bytes("moved-policy", plan.to.as_bytes());
    let safe_plan = safety::Plan::new("migrate", effects, reads)?;
    safe_plan.check_shown(mode)?;
    if matches!(mode, Mode::Commit(_)) {
        commit(repo, mode, relay_args, plan, &safe_plan, beside, json)?;
    } else {
        preview(plan, &safe_plan, beside, json);
    }
    Ok(true)
}

/// What is said of a move that stopped with the policy written and its approval not: a commit, which has reconciled the
/// journal by now, finished it, and a preview names the command that does. The person approved the move before it stopped.
fn finish(repo: &Path, mode: &Mode, beside: Beside<'_>, json: bool) -> Result<(), CliError> {
    let effects = vec![
        Effect::path("write", POLICY_APPROVAL_FILE).detail("the approval of the moved policy"),
    ];
    let reads = safety::Reads::new()
        .path(repo, POLICY_FILE)
        .path(repo, POLICY_APPROVAL_FILE);
    let safe_plan = safety::Plan::new("migrate", effects, reads)?;
    let acts = matches!(mode, Mode::Commit(_));
    let mut log = crate::json_out::Log::new(json);
    if acts {
        log.line(format!(
            "canon migrate: finished the move that stopped: {POLICY_FILE} has the `lint` section and {POLICY_APPROVAL_FILE} its approval"
        ));
    } else {
        safe_plan.remember();
        log.line(format!(
            "canon migrate: a run stopped between {POLICY_FILE} and {POLICY_APPROVAL_FILE}; nothing written. Finish it with: {}",
            safe_plan.commit_command()
        ));
    }
    for line in beside.lines(!acts) {
        log.line(line);
    }
    if !json {
        return Ok(());
    }
    if crate::served::served() {
        served_report(&safe_plan);
        return Ok(());
    }
    let next = if acts {
        crate::status::NextStep {
            command: "canon gate check".to_string(),
            why: "the moved policy is approved; the gate shows it".to_string(),
            actor: crate::status::StepActor::Agent,
            role: None,
        }
    } else {
        crate::status::NextStep {
            command: safe_plan.commit_command(),
            why: "the move a person approved is not finished".to_string(),
            actor: crate::status::StepActor::Agent,
            role: None,
        }
    };
    let shown = if acts {
        safe_plan.committed()
    } else {
        safe_plan.preview()
    };
    crate::json_out::data_with_next(
        "migrate",
        &MigrateReport {
            steps: log.into_lines(),
            policy: None,
            backup_dir: None,
            index_records_written: None,
            index: None,
            left_reviews: beside
                .old_reviews
                .map_or_else(Vec::new, |report| report.left.clone()),
            plan: shown,
        },
        &crate::next::After::fixed(vec![next]),
    );
    Ok(())
}

fn preview(plan: Plan, safe_plan: &safety::Plan, beside: Beside<'_>, json: bool) {
    safe_plan.remember();
    let mut log = crate::json_out::Log::new(json);
    log.line(format!(
        "canon migrate: plan: {POLICY_FILE}: {} move into `lint`; every key and comment outside them stays",
        keys_text(&plan.change.old_keys)
    ));
    for line in plan.change.lint.iter().flat_map(|lint| lint.lines()) {
        log.line(format!("  {line}"));
    }
    if !plan.change.rules.is_empty() {
        log.line("canon migrate: each rule before -> after:");
    }
    for rule in &plan.change.rules {
        log.line(format!("  {rule}"));
    }
    if let Some(line) = plan.change.loosened {
        log.line(format!("canon migrate: note: {line}"));
    }
    for line in beside.lines(true) {
        log.line(line);
    }
    log.line(format!(
        "planDigest {}; nothing written. A person approves it with: {} --approver \"<their name>\"",
        safe_plan.digest(),
        safe_plan.commit_command()
    ));
    if crate::served::served() {
        if json {
            served_report(safe_plan);
        }
        return;
    }
    if json {
        crate::json_out::data_with_next(
            "migrate",
            &report(log, plan.change, beside.old_reviews, safe_plan.preview()),
            &crate::next::After::fixed(vec![crate::status::NextStep {
                command: safe_plan.commit_command(),
                why: "a person reads the rules before and after, then commits the plan with --approver; the moved policy is approved with it".to_string(),
                actor: crate::status::StepActor::Human,
                role: None,
            }]),
        );
    }
}

fn report(
    log: crate::json_out::Log,
    policy: PolicyMove,
    old_reviews: Option<&migrate_pins::Report>,
    plan: safety::Preview,
) -> MigrateReport {
    MigrateReport {
        steps: log.into_lines(),
        policy: Some(policy),
        backup_dir: None,
        index_records_written: None,
        index: None,
        left_reviews: old_reviews.map_or_else(Vec::new, |report| report.left.clone()),
        plan,
    }
}

/// The answer to `canon-server`, which lists the effects of every stage as lines.
fn served_report(plan: &safety::Plan) {
    crate::json_out::data(
        "migrate",
        &Migrate058bReport {
            plan_digest: Some(plan.digest().to_string()),
            effects: plan.effects().iter().map(safety::effect_line).collect(),
            ..Migrate058bReport::default()
        },
    );
}

fn commit(
    repo: &Path,
    mode: &Mode,
    relay_args: &RelayArgs,
    plan: Plan,
    safe_plan: &safety::Plan,
    beside: Beside<'_>,
    json: bool,
) -> Result<(), CliError> {
    // The same question `canon policy approve` asks: a person in their own shell, or an agent with the person's answer.
    let human_call = format!("{} --approver <their name>", safe_plan.commit_command());
    let relay_call = format!(
        "{human_call} --note \"<their own words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>"
    );
    let call = crate::relay::Call {
        via: relay_args.via.as_deref(),
        actor: relay_args.actor.as_deref(),
        approver: relay_args.approver.as_deref(),
        note: relay_args.note.as_deref(),
        relay_ref: relay_args.relay_ref.as_deref(),
    };
    let relay = crate::relay::authorize("canon migrate", &human_call, &relay_call, repo, call)?;
    let quoted_from = relay
        .as_ref()
        .and_then(|_| crate::relay::quoted_from_of(&call));
    let Some(by) = relay_args
        .approver
        .as_deref()
        .map(str::trim)
        .filter(|by| !by.is_empty())
    else {
        return Err(refused(
            "INPUT_INVALID",
            format!("the plan moves the rules of {POLICY_FILE}, and `--approver` names the person who approves that"),
        )
        .reason("MISSING_ARGUMENT")
        .field("/approver")
        .hint(atip::Hint::text(format!(
            "read the rules before and after (`canon migrate`), then run `{human_call}`; nothing was changed"
        ))));
    };
    safe_plan.gate(mode)?;
    let targets = [POLICY_FILE, POLICY_APPROVAL_FILE].map(|file| repo.join(file));
    for target in &targets {
        if let Err(cause) = crate::write_mode::check_writable(target) {
            return Err(crate::write_mode::unwritable(target, &cause));
        }
    }
    let not_written = |e: &dyn std::fmt::Display| {
        failed(
            "WRITE_FAILED",
            format!("the moved policy was not written: {e}"),
        )
        .hint(atip::Hint::text(
            "check that .canon/ is writable and the disk has room, then run `canon migrate` again",
        ))
    };
    let operation_id = new_operation_id();
    let approved_at = Utc::now().to_rfc3339_opts(SecondsFormat::AutoSi, true);
    let approval = plan_approval_of(
        repo,
        plan.to.as_bytes(),
        Start::Migration { from: &plan.from },
        &ApprovalCall {
            by,
            note: relay_args.note.as_deref(),
            approved_at: &approved_at,
            relay: relay.as_ref(),
            quoted_from: quoted_from.as_ref(),
            operation_id: &operation_id,
            idempotency_key: None,
        },
    )
    .map_err(|error| of_approval(&error))?;
    let policy =
        OpTarget::file(repo, POLICY_FILE, plan.to.as_bytes()).map_err(|e| not_written(&e))?;
    let journal = OpJournal::new(
        operation_id,
        "migrate",
        None,
        vec![policy, approval.target],
        Some(&approval.event),
    )
    .map_err(|e| not_written(&e))?;
    execute_op(repo, &journal).map_err(|e| not_written(&e))?;

    let mut log = crate::json_out::Log::new(json);
    log.line(format!(
        "canon migrate: moved {} into `lint` in {POLICY_FILE} ({}), approved by `{by}` in {POLICY_APPROVAL_FILE}",
        keys_text(&plan.change.old_keys),
        policy_digest(plan.to.as_bytes())
    ));
    for line in beside.lines(false) {
        log.line(line);
    }
    if !json {
        return Ok(());
    }
    if crate::served::served() {
        served_report(safe_plan);
    } else {
        crate::json_out::data_with_next(
            "migrate",
            &report(log, plan.change, beside.old_reviews, safe_plan.committed()),
            &crate::next::After::fixed(vec![crate::status::NextStep {
                command: "canon gate check".to_string(),
                why: "the moved policy asks for the same as before; the gate shows it".to_string(),
                actor: crate::status::StepActor::Agent,
                role: None,
            }]),
        );
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The policy `text` as `canon migrate` leaves it.
    pub(crate) fn moved_text(text: &str) -> Result<String, CliError> {
        let policy = serde_yaml::from_str(text).unwrap();
        match moved(&policy).unwrap() {
            Some(moved) => rewrite(text, &policy, &moved).map(|(out, _)| out),
            None => Ok(text.to_string()),
        }
    }

    #[test]
    fn the_section_stands_in_the_place_of_the_first_key_and_what_is_outside_the_keys_keeps_its_bytes()
     {
        let text = "# head\r\nadvisory: null # stays\r\n\r\n# the cap\r\nreviews: # rounds\r\n  max_rounds: 3 # three # do\r\n# at the margin\r\n  # inside\r\n\r\nbriefs: {}\r\n\r\n# fresh\r\nstaleness:\r\n  mode: warn\r\n\r\ndelegation: []\r\n";
        let section = format!("{LEVELS_DOC}lint:\n  rules:\n{ROUNDS_DOC}    review-rounds: {{ level: error, options: {{ max_rounds: 3 }} }}\n    evidence-stale: warn\n").replace('\n', "\r\n");
        assert_eq!(
            moved_text(text).unwrap(),
            format!(
                "# head\r\nadvisory: null # stays\r\n\r\n# the cap\r\n#\r\n{section}\r\nbriefs: {{}}\r\n\r\n# fresh\r\n\r\ndelegation: []\r\n"
            )
        );
    }

    /// `spec_coverage` as `canon init --policy strict` wrote it, with a command name of its time.
    const SCAFFOLDED: &str = "\
spec_coverage:
  # Every scenario in the spec corpus needs evidence (`canon evidence
  # add`). Add `scope: [building, verifying]` to check only scenarios
  # whose subject is in one of those statuses.
  require_evidence: true
  # Every feature surface (`<area>.<surface>`) needs at least one
  # `@case:failure` scenario, so no feature is specified by its golden
  # path alone.
  require_cases: [failure]
  # Every scenario of a subject in `verifying` or `shipped` needs a
  # review (`canon review scenario`) by an actor other than its evidence
  # author, and an open blocker finding on an adopted change blocks.
  require_review: {}
";

    /// The section that asks what [`SCAFFOLDED`] asks, under the comments `canon init` writes.
    fn section_of_the_scaffold(rounds: bool) -> String {
        let rounds = if rounds {
            format!(
                "{ROUNDS_DOC}    review-rounds: {{ level: error, options: {{ max_rounds: 3 }} }}\n"
            )
        } else {
            String::new()
        };
        format!(
            "{LEVELS_DOC}lint:\n  rules:\n{rounds}{REVIEW_DOC}    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n{EVIDENCE_DOC}    evidence-missing: {{ level: error, options: {{ scope: all }} }}\n    evidence-divergent: {{ level: error, options: {{ scope: all }} }}\n{CASES_DOC}    case-missing: {{ level: error, options: {{ scope: all, cases: [failure] }} }}\n"
        )
    }

    #[test]
    fn a_scaffolded_block_goes_whole_with_its_comments_from_the_middle_of_a_policy() {
        let head = "# canon policy level: strict\n# write the rules it is graded by.\n";
        let tail = "\n# To let an agent role approve briefs, uncomment this:\n# delegation:\n";
        let text = format!(
            "{head}{SCAFFOLDED}\n# A change records at most this many review rounds in each stage (plan, code). A later round needs an\n# escalation to the human (`--escalation <ref>` on `canon review brief` and `canon finding add`).\nreviews:\n  max_rounds: 3\n{tail}"
        );
        assert_eq!(
            moved_text(&text).unwrap(),
            format!("{head}#\n{}{tail}", section_of_the_scaffold(true))
        );
    }

    #[test]
    fn a_scaffolded_block_goes_whole_with_its_comments_from_the_end_of_a_policy() {
        let head = "# mine\ntrust_required: {}\n";
        assert_eq!(
            moved_text(&format!("{head}{SCAFFOLDED}")).unwrap(),
            format!("{head}{}", section_of_the_scaffold(false))
        );
    }

    #[test]
    fn a_policy_on_one_line_is_not_edited() {
        let error = moved_text("{ reviews: { max_rounds: 3 }, briefs: {} }\n").unwrap_err();
        assert!(error.message().contains("review-rounds: { level: error"));
    }

    #[test]
    fn an_experimental_key_that_asked_nothing_leaves_no_section() {
        assert_eq!(
            moved_text("experimental: {}\nbriefs: {}\n").unwrap(),
            "briefs: {}\n"
        );
        assert_eq!(moved_text("experimental:\n").unwrap(), "");
    }
}
