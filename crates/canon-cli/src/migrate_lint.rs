//! The stage of `canon migrate` that moves the keys which set the lint rules before 0.72 (`reviews`, `staleness`,
//! `test_targets`, `spec_coverage`, `experimental.evidence_binding`) into the `lint` section of `.canon/policy.yaml`.
//!
//! It is a plan of its own, after every other stage, because a person has to approve it: the policy and its approval are
//! written in one operation of [`crate::op_journal`], so neither stands without the other. What the keys mean is read by
//! [`canon_gate::lint::moved`]; a key that does not read refuses the stage, and no value is guessed.
//!
//! The edit is textual and keeps every other byte. What was said in comments beside an old key stands above `lint:`, except
//! the lines an earlier `canon init` wrote about those keys. The result is refused unless it parses to exactly the policy
//! with the keys moved and asks every rule for the same.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;

use canon_gate::lint::{
    moved, next_history, Before, Level, LintSection, Moved, RuleId, Setting, OLD_KEYS, RULES,
};
use canon_model::files::approval::PolicyHistoryStep;
use canon_model::paths::{POLICY_APPROVAL_FILE, POLICY_FILE};
use chrono::{DateTime, SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::Serialize;
use serde_yaml::Value;

use crate::cli_error::{failed, refused, CliError, CliErrorExt as _};
use crate::lint_view::{setting_text, OptionValue, RuleSince};
use crate::migrate::{newline_of, MigrateReport, RelayArgs};
use crate::migrate_058b::Migrate058bReport;
use crate::migrate_pins;
use crate::op_journal::{execute_op, new_operation_id, reconcile_ops, OpJournal, OpTarget};
use crate::policy_approval::{
    approval_state, plan_approval_of, policy_digest, require_valid_text, ApprovalCall,
    ApprovalState, PolicyApprovalError, Start,
};
use crate::safety::{self, Effect, Mode};

/// The time of a step for what held from the beginning.
const BEGINNING: &str = "1970-01-01T00:00:00Z";

/// The comments `canon init` wrote about the old keys. They tell to uncomment keys that are gone.
const OLD_SCAFFOLD: &str = "\
Every scenario in the spec corpus needs evidence (`canon evidence
add`). Add `scope: [building, verifying]` to check only scenarios
whose subject is in one of those statuses.
Every feature surface (`<area>.<surface>`) needs at least one
`@case:failure` scenario, so no feature is specified by its golden
path alone.
require_cases: [failure]
Every scenario of a subject in `verifying` or `shipped` needs a
review (`canon reviews scenario`) by an actor other than its evidence
author, and an open blocker finding on an adopted change blocks.
require_review: {}
To raise the level, uncomment what the next level adds below and
change the level line at the top of this file; a human approves the
edit with `canon policy approve --approver <who>`.
standard:
strict:
strict, on top of standard:
A change records at most this many review rounds in each stage (plan, code). A later round needs an
escalation to the human (`--escalation <ref>` on `canon reviews brief` and `canon findings create`).
";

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
    let empty = moved.lint == LintSection::default();
    if policy.get("lint").is_some() && !empty {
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
    let at = now.to_rfc3339_opts(SecondsFormat::Secs, true);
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
    let mut spans = keys
        .iter()
        .map(|key| span(&lines, key))
        .collect::<Option<Vec<_>>>()?;
    spans.sort_by_key(|span| span.start);
    let first = spans.first()?.start;
    let known: BTreeSet<&str> = OLD_SCAFFOLD.lines().collect();
    let mut comments = Vec::new();
    // The comment right above a key belongs to it. Above the first one it stays where it is.
    let mut gone: Vec<Range<usize>> = Vec::new();
    for span in spans {
        let above = lines[..span.start]
            .iter()
            .rposition(|line| !line.starts_with('#'))
            .map_or(0, |last| last + 1);
        let start = if span.start == first {
            first
        } else {
            above.max(gone.last().map_or(0, |span| span.end))
        };
        let mut scan = Scan::default();
        comments.extend(
            lines[start..span.end]
                .iter()
                .filter_map(|line| scan.comment(line))
                .filter(|comment| {
                    let said = comment.trim_start_matches(['#', ' ']).trim_end();
                    !said.is_empty() && !known.contains(said)
                }),
        );
        gone.push(start..span.end);
    }
    let mut out = String::with_capacity(text.len());
    for (at, line) in lines.iter().enumerate() {
        if at == first {
            for line in comments
                .iter()
                .map(String::as_str)
                .chain(section.into_iter().flat_map(str::lines))
            {
                out.push_str(line);
                out.push_str(nl);
            }
        }
        let is_gone = |at: usize| gone.iter().any(|span| span.contains(&at));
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

/// Finds the comments of YAML lines read in order: a `#` in a quoted or a block scalar starts none.
#[derive(Default)]
struct Scan {
    quote: Option<char>,
    /// The indent of the key whose block scalar is being read.
    block: Option<usize>,
}

impl Scan {
    /// The comment of `line` as a line of its own. One that stood behind a key names that key.
    fn comment(&mut self, line: &str) -> Option<String> {
        let line = line.trim_end();
        let indent = line.len() - line.trim_start().len();
        if let Some(key) = self.block {
            if line.is_empty() || indent > key {
                return None;
            }
            self.block = None;
        }
        let start = self.start(line);
        let code = line[..start.unwrap_or(line.len())].trim();
        if self.quote.is_none() {
            let word = code.rsplit([' ', '\t']).next().unwrap_or_default();
            let opens = word
                .strip_prefix(['|', '>'])
                .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit() || "+-".contains(c)));
            self.block = opens.then_some(indent);
        }
        let comment = &line[start?..];
        let key = code
            .trim_start_matches("- ")
            .split(':')
            .next()
            .unwrap_or_default();
        let named = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        Some(if named {
            format!("# {key}: {}", comment.trim_start_matches(['#', ' ']))
        } else {
            comment.to_string()
        })
    }

    /// Where the comment of `line` starts.
    fn start(&mut self, line: &str) -> Option<usize> {
        let (mut before, mut solid) = (' ', ':');
        let mut chars = line.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            match self.quote {
                Some('"') if c == '\\' => {
                    chars.next();
                }
                Some(quote) if c == quote => {
                    if quote == '\'' && chars.peek().is_some_and(|(_, next)| *next == quote) {
                        chars.next();
                    } else {
                        self.quote = None;
                    }
                }
                Some(_) => {}
                None if c == '#' && before.is_whitespace() => return Some(at),
                // A quote opens a scalar only where one can start.
                None if matches!(c, '"' | '\'') && ":,[{-".contains(solid) => {
                    self.quote = Some(c);
                }
                None => {}
            }
            before = c;
            if !c.is_whitespace() {
                solid = c;
            }
        }
        None
    }
}

/// The section as canon writes it: a rule a line, in the order of the table of rules.
fn section_text(lint: &LintSection) -> String {
    let mut out = String::from("lint:\n");
    if !lint.exclude_lanes.is_empty() {
        let lanes = lint.exclude_lanes.iter().map(String::as_str).collect();
        out.push_str(&format!("  exclude_lanes: {}\n", flow(&lanes)));
    }
    if !lint.rules.is_empty() {
        out.push_str("  rules:\n");
    }
    for name in RULES.iter().map(|spec| spec.id.as_str()) {
        if let Some(setting) = lint.rules.get(name) {
            out.push_str(&format!("    {name}: {}\n", flow(setting)));
        }
    }
    out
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

/// The stage, when the policy has an old key: `None` when there is nothing to move.
///
/// `old_reviews` is what the run found of the reviews from before 0.23: this stage changes none, and its answer names the
/// ones that do not count, as every `canon migrate` does.
pub(crate) fn run(
    repo: &Path,
    mode: &Mode,
    relay: &RelayArgs,
    old_reviews: Option<&migrate_pins::Report>,
    json: bool,
) -> Option<u8> {
    match stage(repo, mode, relay, old_reviews, json) {
        Ok(done) => done.then_some(0),
        Err(error) => Some(error.emit("canon migrate", json)),
    }
}

/// The stage on a server. Without `--approver` the policy waits: that is said in a warning and holds up nothing, so a
/// repository moves in and its records are laid out without a person.
pub(crate) fn run_served(repo: &Path, mode: &Mode, relay: &RelayArgs, json: bool) -> Option<u8> {
    if relay.approver.is_some() || matches!(mode, Mode::Commit(_)) {
        return run(repo, mode, relay, None, json);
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
        format!("{state}. Whoever runs the server shows this to that person, and with their answer runs `canon-server migrate --repository <owner/name> --approver <their name> --note \"<their own words>\" --relayed-via <the question tool> --relay-ref <source>`"),
    );
    None
}

/// Whether there was anything to move.
fn stage(
    repo: &Path,
    mode: &Mode,
    relay_args: &RelayArgs,
    old_reviews: Option<&migrate_pins::Report>,
    json: bool,
) -> Result<bool, CliError> {
    if matches!(mode, Mode::Commit(_)) {
        // A run that stopped between the policy and its approval is finished first.
        reconcile_ops(repo).map_err(crate::op_journal::OpJournalError::into_cli_error)?;
    }
    let Some(plan) = plan(repo)? else {
        return Ok(false);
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
        commit(repo, mode, relay_args, plan, &safe_plan, old_reviews, json)?;
    } else {
        preview(plan, &safe_plan, old_reviews, json);
    }
    Ok(true)
}

fn preview(
    plan: Plan,
    safe_plan: &safety::Plan,
    old_reviews: Option<&migrate_pins::Report>,
    json: bool,
) {
    safe_plan.remember();
    let mut log = crate::json_out::Log::new(json);
    log.line(format!(
        "canon migrate: plan: {POLICY_FILE}: {} move into `lint`; every other key and comment stays",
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
    for line in old_reviews
        .into_iter()
        .flat_map(|report| report.lines(true))
    {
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
            &report(log, plan.change, old_reviews, safe_plan.preview()),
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
    old_reviews: Option<&migrate_pins::Report>,
    json: bool,
) -> Result<(), CliError> {
    // The same question `canon policy approve` asks: a person in their own shell, or an agent with the person's answer.
    let human_call = format!("{} --approver <their name>", safe_plan.commit_command());
    let relay_call = format!("{human_call} --note \"<their own words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>");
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
    let approved_at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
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
    for line in old_reviews
        .into_iter()
        .flat_map(|report| report.lines(false))
    {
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
            &report(log, plan.change, old_reviews, safe_plan.committed()),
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
    fn the_section_stands_in_the_place_of_the_first_key_and_the_rest_keeps_its_bytes() {
        let text = "# head\r\nadvisory: null # stays\r\n\r\n# the cap\r\nreviews: # rounds\r\n  max_rounds: 3 # three # do\r\n# at the margin\r\n  # inside\r\n\r\nbriefs: {}\r\n\r\n# fresh\r\nstaleness:\r\n  mode: warn\r\n\r\ndelegation: []\r\n";
        assert_eq!(
            moved_text(text).unwrap(),
            "# head\r\nadvisory: null # stays\r\n\r\n# the cap\r\n# reviews: rounds\r\n# max_rounds: three # do\r\n# at the margin\r\n# inside\r\n# fresh\r\nlint:\r\n  rules:\r\n    review-rounds: { level: error, options: { max_rounds: 3 } }\r\n    evidence-stale: warn\r\n\r\nbriefs: {}\r\n\r\ndelegation: []\r\n"
        );
    }

    #[test]
    fn a_hash_in_a_scalar_is_no_comment() {
        let mut scan = Scan::default();
        let found: Vec<String> = [
            "  mode: { cel: \"a # b\" } # one",
            "  cel: |",
            "    x # y",
            "  don't: 'it''s # no' # two",
            "  a#b: 1",
        ]
        .iter()
        .filter_map(|line| scan.comment(line))
        .collect();
        assert_eq!(found, ["# mode: one", "# two"]);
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
