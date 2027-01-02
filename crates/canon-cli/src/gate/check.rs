//! Running `canon gate check`: every record it reads is read here (and in [`collect_violations`]), then judged and answered.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_gate::lint::{Level, RuleId};
use canon_gate::staleness::Unresolvable;
use canon_gate::{FailureClass, GateContext, GateReport, Violation};
use canon_model::{ChangeId, EvidenceRecord, MilestoneContent, MilestoneEvent, RecordKind, paths};
use canon_policy::SchemaRegistry;
use canon_store::code_commit;
use canon_store::git_tier::GitTier;
use canon_store::tier::TierQuery;
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize as _;
use serde_json::Value;

use crate::cli_error::{CliError, CliErrorExt};
use crate::context::resolve_repo_root;
use crate::gate::report::violation_row;
use crate::gate::text::{
    format_accepted_divergences, format_advisory_mode, format_binding_summary,
    format_brief_overrides, format_coverage_off_advisory, format_formal_changes,
    format_gate_report, format_lint_told, format_lowered, format_passed_over,
    format_review_advisories, format_unstored_attachments, lowered, test_target_advisories,
    warned_gaps,
};
use crate::gate::{
    Asked, GateAddedAssumption, GateAdvisory, GateAdvisoryMode, GateAlcoaComplete,
    GateAlcoaOriginal, GateAlcoaSummary, GateAsked, GateCheckReport, GatePassedOver,
    GateRemovedProperty, GateTriggerClaim, GateViolation, GateWaivedRequirement, checked_ctx,
    collect_violations,
};
use crate::pull_request::{PullRequest, Scope, Verdict};
use crate::record_scope::Judged;

/// How many committed records carry the note of advisory mode. Each kind is asked of the snapshot the check already read.
fn advisory_records(gate_context: &GateContext) -> usize {
    [
        RecordKind::Evidence,
        RecordKind::Review,
        RecordKind::Finding,
        RecordKind::WorkflowEvent,
        RecordKind::ScenarioState,
        RecordKind::Subject,
    ]
    .into_iter()
    .filter_map(|kind| gate_context.records().ledger(kind).ok())
    .flat_map(|read| &read.records)
    .filter(|raw| raw.0.get(crate::advisory::KEY).is_some())
    .count()
}

/// `canon gate check [--repo] [--release]` (task 1.9, the dispatcher):
/// assembles `canon_gate::check_set(release)` (coverage/ledger/staleness/
/// trust-ladder, plus the release-scoped `ReleaseTrustCheck` when
/// `--release` is given — `canon_gate::dispatch`'s own module doc: the
/// dispatcher never drops `TrustLadderCheck` when a release profile is
/// engaged) and runs it over the resolved repo's `GateContext`.
///
/// With `pull_request` only the changes linked to it and the policy are judged ([`crate::pull_request`]). With `rev`, or
/// where the environment names a commit, the code is that commit's ([`canon_store::code_commit`]), and one that is not in
/// the repository is `unverifiable`.
pub fn run_check(repo: &Path, asked: &CheckAsked<'_>, json: bool) -> u8 {
    check(repo, asked, Reads::Picked, json).emit(json)
}

/// What `canon gate check` is asked.
#[derive(Debug, Clone, Copy, Default)]
pub struct CheckAsked<'a> {
    pub release: bool,
    pub pull_request: Option<&'a crate::links::PullRequestRef>,
    pub rev: Option<&'a str>,
    pub diff: Option<&'a str>,
    pub change: Option<&'a ChangeId>,
}

/// The records a check reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reads {
    /// Those the linked changes turn on, where a pull request is asked about and the index can tell them (#374).
    Picked,
    Every,
}

/// What a check came to.
#[derive(Debug)]
pub struct Answer {
    /// Why the check does not pass; the report is absent when nothing was judged.
    pub failure: Option<CliError>,
    pub report: Option<GateCheckReport>,
    pub meta: serde_json::Value,
    /// The records it was judged by.
    pub reads: Reads,
}

impl Answer {
    fn refused(refusal: CliError) -> Self {
        Self {
            failure: Some(refusal),
            report: None,
            meta: serde_json::Value::Null,
            reads: Reads::Every,
        }
    }

    fn of(failure: Option<CliError>, report: GateCheckReport, meta: serde_json::Value) -> Self {
        Self {
            failure,
            report: Some(report),
            meta,
            reads: Reads::Every,
        }
    }

    pub fn exit(&self) -> u8 {
        self.failure.as_ref().map_or(0, CliErrorExt::exit)
    }

    fn emit(self, json: bool) -> u8 {
        const COMMAND: &str = "canon gate check";
        match (self.failure, self.report) {
            (Some(failure), Some(report)) => {
                failure.emit_with_data_and_meta(COMMAND, json, &report, self.meta)
            }
            (Some(failure), None) => failure.emit(COMMAND, json),
            (None, report) => {
                if let Some(report) = report.filter(|_| json) {
                    crate::json_out::data_with_meta("gate check", &report, self.meta);
                }
                0
            }
        }
    }
}

/// [`run_check`] before its report is printed; what it says to a person on the way is printed unless `json`. A test holds
/// [`Reads::Picked`] to [`Reads::Every`]: the records picked are to give the answer of all of them.
pub fn check(repo: &Path, asked: &CheckAsked<'_>, reads: Reads, json: bool) -> Answer {
    let &CheckAsked {
        release,
        pull_request,
        rev,
        diff,
        change,
    } = asked;
    let repo = resolve_repo_root(repo);
    if let Err(refusal) = crate::change_read::name_commit(rev) {
        return Answer::refused(refusal);
    }
    let _one_answer = crate::one_answer::hold();
    crate::legacy::announce(&repo);
    // Records that are missing since a server's git host was put back: read first, for a link among them names the change
    // a pull request belongs to.
    let missing = match crate::missing::read(&repo) {
        Ok(missing) => missing,
        Err(error) => {
            let unread = pull_request.map(PullRequest::unread);
            return unverifiable_check(unread.as_ref(), vec![error.message().to_string()], json);
        }
    };
    let missing_links = missing
        .as_ref()
        .map_or(&[][..], |missing| missing.links.as_slice());
    let asked_for = match pull_request {
        None => None,
        Some(asked) => match PullRequest::read(&repo, asked, missing_links) {
            Ok(read) => Some(read),
            // The number names no one pull request: the caller's to say which.
            Err(error) if error.field_pointer().is_some() => return Answer::refused(error),
            Err(error) => {
                let why = format!(
                    "the links of the changes cannot be read: {}",
                    error.message()
                );
                return unverifiable_check(Some(&PullRequest::unread(asked)), vec![why], json);
            }
        },
    };
    // When `--pull-request` is passed without `--diff` and the repository defines file-based `workflows.triggers`,
    // resolve the pull request diff range automatically from git refs. Fail closed (`unverifiable`) if the range cannot
    // be determined so file triggers are never silently skipped.
    let resolved_diff: Option<String> = match (&asked_for, diff) {
        (Some(_), None) => match crate::workflow::commands::has_triggers(&repo) {
            Ok(true) => {
                if let Some(err) = code_commit::named().and_then(|_| {
                    crate::git_rev::resolve_rev(&repo, crate::git_rev::DEFAULT_REV).err()
                }) {
                    return unverifiable_check(
                        asked_for.as_ref(),
                        vec![err.message().to_string()],
                        json,
                    );
                }
                match crate::gate_diff::resolve_pull_request_diff(&repo, rev) {
                    Ok(range) => Some(range),
                    Err(why) => {
                        let reason = format!(
                            "file-based workflow triggers were not evaluated because the pull request diff range could not be determined ({why}); pass --diff <base>..<head>"
                        );
                        let hint = crate::served::or(
                            "pass `--diff <base>..<head>` with the pull request's base and head commits, then run `canon gate check` again; nothing was judged as passing",
                            "pass `--diff <base>..<head>` with two full commit ids the server holds, then run `canon gate check` again; nothing was judged as passing",
                        );
                        return unverifiable_check_with_hint(
                            asked_for.as_ref(),
                            vec![reason],
                            hint,
                            json,
                        );
                    }
                }
            }
            Ok(false) => None,
            Err(refusal) => return Answer::refused(refusal),
        },
        _ => None,
    };
    let effective_diff = diff.or(resolved_diff.as_deref());
    // Leaving the link out does not go around the workflows the range triggers (#480).
    let raised = match (&asked_for, effective_diff) {
        (Some(asked), Some(range)) if asked.changes.is_empty() => {
            crate::workflow::commands::unlinked_violations(&repo, range)
        }
        _ => Ok(Vec::new()),
    };
    if let Some(asked) = &asked_for {
        let raised = raised.as_ref().map_or(0, Vec::len);
        crate::say_raw!(json, "canon gate check: {}", asked.text(raised));
    }
    if let Some(missing) = &missing {
        let judged = match &asked_for {
            Some(asked) => Some(asked.changes.as_slice()),
            None => change.map(std::slice::from_ref),
        };
        if missing.stops(judged) {
            return stopped_by_missing(asked_for.as_ref(), missing, judged);
        }
    }
    if let Some(asked) = asked_for.as_ref().filter(|asked| asked.changes.is_empty()) {
        return match raised {
            Ok(raised) => answer_unlinked(&repo, asked, raised, missing, json),
            Err(refusal) => Answer::refused(refusal),
        };
    }
    let mut unread: Vec<String> = code_commit::named()
        .and_then(|_| crate::git_rev::resolve_rev(&repo, crate::git_rev::DEFAULT_REV).err())
        .map(|error| error.message().to_string())
        .into_iter()
        .collect();
    let registry = SchemaRegistry::load();
    // The ONE `Utc::now()` call for this invocation (s21
    // `deterministic-gate-clock` D6, mirroring `scaffold.rs`'s
    // `run_scenario_new`/`run_feature_new` dispatch-boundary idiom) —
    // every check this run engages reads `gate_context.now`, never its
    // own wall-clock read.
    let now = Utc::now();
    // Told after what comes before it, but a pull request is asked which files its range brings in.
    let diff_read = effective_diff.map(|range| crate::gate_diff::read(&repo, range));
    let brought = match &diff_read {
        Some(Ok(read)) if asked_for.is_some() => crate::pull_request::brought_in(&read.paths),
        _ => BTreeSet::new(),
    };
    // with no change left to ask, the triggers of the range are asked of those it touches
    let ranged = match (&asked_for, &diff_read) {
        (Some(asked), Some(Ok(read))) if asked.all_closed => {
            crate::workflow::commands::changes_of_diff(&repo, read)
        }
        _ => Vec::new(),
    };
    let picked = asked_for.as_ref().filter(|_| reads == Reads::Picked);
    let mut judged = picked.and_then(|asked| {
        let ledger = checked_ctx(&repo).ok()?.ledger_root;
        Judged::of(&repo, &ledger, &asked.changes, &ranged)
    });
    // The one load of the ledger: what of the linked changes cannot be read is asked of it too.
    let load = |of: Option<&Judged>, every: bool| {
        checked_ctx(&repo).and_then(|ctx| {
            match (of, every) {
                (Some(of), true) => {
                    let (records, promoted) = (of.records.clone(), of.promoted.clone());
                    GateContext::load_to_judge_over(ctx, records, promoted, &registry, now)
                }
                (Some(of), false) => {
                    GateContext::load_over(ctx, of.records.clone(), &registry, now)
                }
                (None, true) => GateContext::load_to_judge(ctx, &registry, now),
                (None, false) => GateContext::load(ctx, &registry, now),
            }
            .map_err(|e| crate::read_cause::repo_error(e.to_string()))
        })
    };
    let mut loaded = None;
    if let Some(asked) = &asked_for {
        let first = load(judged.as_ref(), true);
        // A judgement reads more than says whether a change reads. Where that stops the load, the load without it answers
        // for the changes, and the stop is told after what comes before it.
        let plain = first.is_err().then(|| load(judged.as_ref(), false));
        unread.extend(asked.unreadable(&repo, plain.as_ref().unwrap_or(&first).as_ref()));
        loaded = Some(first);
    }
    if !unread.is_empty() {
        return Answer {
            reads: read_by(judged.as_ref()),
            ..unverifiable_check(asked_for.as_ref(), unread, json)
        };
    }
    let diff_read = match diff_read.transpose() {
        Ok(read) => read,
        Err(e) => return Answer::refused(e),
    };
    let mut gate_context = match loaded.unwrap_or_else(|| load(None, true)) {
        Ok(gc) => gc,
        Err(e) => return Answer::refused(e),
    };
    // A spec root the index of scenarios cannot be refreshed from is judged by the records there are, which are all read.
    if judged
        .as_ref()
        .is_some_and(|of| !crate::inventory::overlay_picked(&mut gate_context, of.index_current))
    {
        judged = None;
        gate_context = match load(None, true) {
            Ok(gc) => gc,
            Err(e) => return Answer::refused(e),
        };
    }
    let reads = read_by(judged.as_ref());
    let elsewhere = judged.map(|of| of.elsewhere);

    // The code as it stands (D7b): the staleness check compares each record's code tree with it, not commits.
    let code_tree = crate::reverify::CodeTreeMemo::kept();
    gate_context.code_tree = code_tree.get(&repo).map(str::to_string);

    // A stale scenario index is graded as the refresh would leave it, in memory: a read command writes nothing.
    if elsewhere.is_none() {
        crate::inventory::overlay_stale_index(&mut gate_context);
    }
    crate::brief_findings::attach(&mut gate_context);
    let scope = asked_for.as_ref().map(|asked| {
        Scope::of(
            &repo,
            &gate_context,
            &asked.changes,
            elsewhere.as_ref(),
            brought,
            ranged
                .into_iter()
                .filter(|change| !gate_context.set_aside.is_closed(change))
                .collect(),
        )
    });
    // A closed change owes no workflow step.
    let changes: Vec<ChangeId> = match &asked_for {
        Some(asked) => asked
            .changes
            .iter()
            .filter(|change| !gate_context.set_aside.is_closed(change))
            .cloned()
            .collect(),
        None => change.cloned().into_iter().collect(),
    };
    let (mut found, waived_requirements, chore_gaps, trigger_claims) = collect_violations(
        &repo,
        &gate_context,
        &code_tree,
        &Asked {
            release,
            diff: diff_read.as_ref(),
            changes: &changes,
            scope: scope.as_ref(),
            pull_request: asked_for.as_ref().map(|asked| &asked.asked),
            elsewhere: elsewhere.as_ref(),
            judge_records: true,
        },
    );
    // What the range takes away from the items of the design. It is of the diff, whichever changes are judged.
    let items = match effective_diff.map(|range| crate::items::gone::judge(&repo, range)) {
        None => crate::items::gone::Judged::default(),
        Some(Ok(items)) => items,
        Some(Err(error)) => return Answer::refused(error),
    };
    found.extend(items.violations);
    // Direct edits to milestone target dates in the roadmap file require a matching `milestone_event`.
    if let Some(range) = effective_diff {
        match milestone_target_diff_violations(&repo, range) {
            Ok(violations) => found.extend(violations),
            Err(error) => return Answer::refused(error),
        }
    }
    // A feature file with no scenario yet fails the check of the change it is of, whichever records were judged.
    let stubs = crate::gate::stubs::judge(&repo, diff_read.as_ref(), true);
    found.extend(stubs.violations);
    // With an old key left no level can be told: by its default a rule reports what the policy may have turned off.
    if gate_context.policy.lint.has_old_keys() {
        found.retain(|violation| !violation.is_lint());
    }
    // What could not be read leaves the check without a verdict; a check that names no commit and no pull request says it
    // as the violation it is.
    let mut reasons: Vec<String> = Vec::new();
    if code_commit::named().is_some() || scope.is_some() {
        reasons.extend(
            found
                .iter()
                .filter(|violation| crate::pull_request::is_unread(violation))
                .map(canon_gate::Violation::line),
        );
        if code_commit::named().is_some() && gate_context.code_tree.is_none() {
            reasons.push("the code of the commit cannot be read".to_string());
        }
    }
    // Whether what an advisory names belongs to this check: another change's is not listed.
    let ours = |subject: &str| scope.as_ref().is_none_or(|scope| scope.holds(subject));
    let mode = crate::advisory::mode(&repo, now);
    let Judgement {
        advisory_mode,
        warned,
        told,
        report,
    } = under_mode(&mode, now, found);
    if let Some(mode) = &advisory_mode {
        crate::say_raw!(json, "{}", format_advisory_mode(mode, &warned));
    }
    let mut advisories: Vec<GateAdvisory> = Vec::new();
    let advisory = |kind: &str, message: String, items: Vec<String>| GateAdvisory {
        kind: kind.to_string(),
        message,
        items,
    };
    for notice in items.notices {
        let shown: String = notice.shown.iter().map(|l| format!("  {l}\n")).collect();
        crate::say_raw!(json, "\nadvisory: {}\n{shown}", notice.message);
        advisories.push(advisory(notice.kind, notice.message, notice.items));
    }
    if let Some(untold) = stubs.untold {
        crate::say_raw!(json, "{}", format_untold_stubs(&untold));
        advisories.push(untold);
    }
    let formal_changes = canon_gate::formal_changes_scoped(&gate_context, ours);
    if !formal_changes.is_empty() {
        crate::say_raw!(json, "{}", format_formal_changes(&formal_changes));
    }
    let coverage = gate_coverage(&repo, &gate_context, scope.as_ref());
    let unverifiable = report.is_clean()
        && coverage.examined_nothing()
        && diff.is_none()
        && change.is_none()
        && asked_for.is_none();
    if unverifiable {
        crate::say_raw!(
            json,
            "canon gate check: unverifiable — nothing to examine (0 scenarios, 0 subjects, 0 changes, 0 evidence records)\n"
        );
    } else {
        crate::say_raw!(json, "{}", format_gate_report(&report));
    }
    crate::say_raw!(json, "{}", format_lint_told(&told, scope.is_some()));
    let cells = gate_context.stale_cells(ours);
    let stale_evidence = crate::stale_list::Listing::new(&repo, &gate_context, &code_tree).groups(
        &cells,
        &chore_gaps.iter().collect::<Vec<_>>(),
        |_| true,
    );
    if !stale_evidence.is_empty() {
        crate::say_raw!(json, "\n{}", crate::stale_list::text(&stale_evidence, ""));
    }
    let waived_lines: String = waived_requirements
        .iter()
        .map(crate::workflow::commands::WaivedRequirement::line)
        .collect();
    let waived_requirements: Vec<GateWaivedRequirement> = waived_requirements
        .into_iter()
        .map(|met| GateWaivedRequirement {
            trigger: met.trigger,
            change: met.change.as_str().to_string(),
            role: met.role,
            reason: met.reason,
            rationale: met.rationale,
        })
        .collect();
    if !waived_lines.is_empty() {
        crate::say_raw!(json, "\nrequirements met by a waiver:\n{waived_lines}");
    }
    if !trigger_claims.is_empty() {
        let lines: String = trigger_claims.iter().map(GateTriggerClaim::line).collect();
        crate::say_raw!(
            json,
            "\ntriggers asked by the `touches` of the briefs:\n{lines}"
        );
    }
    // Of the whole repository, as the sources of items are.
    let (unlisted, unread) = match &scope {
        None => crate::works::items::unlisted_scenarios(&repo),
        Some(_) => Default::default(),
    };
    if !unlisted.is_empty() || !unread.is_empty() {
        let entries = (!unlisted.is_empty()).then(|| {
            format!(
                "{} entry(s) of `items.sources` list a scenario there is none of, and are not built",
                unlisted.len()
            )
        });
        let sources = (!unread.is_empty()).then(|| {
            format!(
                "{} source(s) of items cannot be read, so what entries list was not all checked",
                unread.len()
            )
        });
        let said: Vec<String> = entries.into_iter().chain(sources).collect();
        let message = format!("{} — not failing the gate", said.join("; "));
        let named: Vec<String> = unlisted.into_iter().chain(unread).collect();
        let lines: String = named.iter().map(|line| format!("  {line}\n")).collect();
        crate::say_raw!(json, "\nadvisory: {message}:\n{lines}");
        advisories.push(advisory("unknown_scenarios", message, named));
    }
    if let crate::advisory::Mode::Off { why } = &mode {
        let message = format!("advisory mode is off: {why}");
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(advisory("advisory_off", message, Vec::new()));
    }
    // What an advisory below counts over the whole repository is not said of a pull request.
    let marked = if scope.is_none() {
        advisory_records(&gate_context)
    } else {
        0
    };
    if marked > 0 {
        let message = format!(
            "{marked} record(s) of the ledger were written under advisory mode past a missing process step"
        );
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(advisory("advisory_records", message, Vec::new()));
    }
    let concurrent = crate::workflow::commands::concurrent_notes(&repo, &gate_context, |change| {
        scope
            .as_ref()
            .is_none_or(|scope| scope.holds_change(change))
    });
    if !concurrent.is_empty() {
        let message = format!(
            "{} record(s) written by writers who did not see each other, to read over; none fails the gate",
            concurrent.len()
        );
        let lines: String = concurrent
            .iter()
            .map(|note| format!("  {note}\n"))
            .collect();
        crate::say_raw!(json, "\nadvisory: {message}\n{lines}");
        advisories.push(advisory("concurrent_events", message, concurrent));
    }
    if let Some(path) = crate::roadmap::missing_unrequired(&repo) {
        let message = format!(
            "roadmap file `{path}`, which canon.yaml names, is missing — not failing the gate; `canon roadmap check` fails on it"
        );
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(advisory("roadmap_missing", message, vec![path]));
    }
    if let Some(count) = canon_gate::spec_coverage::coverage_off_scenarios(&gate_context, ours) {
        crate::say_raw!(json, "{}", format_coverage_off_advisory(count));
        advisories.push(advisory(
            "spec_coverage_off",
            format!(
                "{count} scenario(s) are not checked for evidence; see {}",
                crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
            ),
            Vec::new(),
        ));
    }
    if let Some(line) = crate::policy_approval::advisory(&repo)
        .map(|warning| warning.message)
        .filter(|_| crate::policy_approval::closed_failure(&repo).is_none())
    {
        crate::say_raw!(json, "\nadvisory: {line}\n");
        advisories.push(advisory("policy_approval", line, Vec::new()));
    }
    // The policy's code scopes (0.38): what a chore or fix is let off by them, as status says it, and what is wrong with the declarations. Neither blocks.
    let exemption_entries: Vec<(canon_model::files::brief::Kind, String)> = canon_gate::spec_coverage::latest_subjects(&gate_context)
        .into_iter()
        .filter(|s| matches!(s.status, canon_model::SubjectStatus::Building | canon_model::SubjectStatus::Verifying))
        .flat_map(|s| {
            crate::reverify::chore_exemptions(&repo, &gate_context, &code_tree, s).into_iter().filter(|(change, ..)| ours(change.as_str())).map(move |(change, kind, scenarios, keys)| {
                let line = format!("{}: {} change `{}`: {scenarios} scenario(s) need no new evidence by code scope ({}): no path in their scope changed since their evidence", s.subject_id.as_str(), kind.as_str(), change.as_str(), keys.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", "));
                (kind, line)
            })
        })
        .collect();
    if !exemption_entries.is_empty() {
        let all_chore = exemption_entries
            .iter()
            .all(|(kind, _)| *kind == canon_model::files::brief::Kind::Chore);
        let all_fix = exemption_entries
            .iter()
            .all(|(kind, _)| *kind == canon_model::files::brief::Kind::Fix);
        let (heading_kind, summary_kind) = if all_chore {
            ("chore", "chore(s)")
        } else if all_fix {
            ("fix", "fix(es)")
        } else {
            ("chore/fix", "chore/fix change(s)")
        };
        let exemptions: Vec<String> = exemption_entries
            .into_iter()
            .map(|(_, line)| line)
            .collect();
        crate::say_raw!(
            json,
            "\nadvisory: {} {heading_kind} scope exemption(s):\n{}\n",
            exemptions.len(),
            exemptions
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory(
            "chore_code_scopes",
            format!(
                "{} {summary_kind} are let off evidence by the policy's code scopes — not failing the gate",
                exemptions.len()
            ),
            exemptions,
        ));
    }
    let scope_warnings = crate::reverify::scope_warnings(&repo, &gate_context, &code_tree);
    if !scope_warnings.is_empty() {
        crate::say_raw!(
            json,
            "\nadvisory: {} code scope problem(s) in {}:\n{}\n",
            scope_warnings.len(),
            crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE),
            scope_warnings
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory(
            "code_scopes",
            format!(
                "{} code scope problem(s) in {} — not failing the gate",
                scope_warnings.len(),
                crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
            ),
            scope_warnings,
        ));
    }
    // The cells of passing evidence whose base commit git could not read (0.39): staleness could not be judged for them, and the verdicts above are what they were.
    let all = gate_context.staleness_unresolvable();
    let unresolvable = match &scope {
        None => all.named(&gate_context),
        // a server that judges a part, a pull request, says it of that part
        Some(_) if code_commit::named().is_some() => all.of(ours).named(&gate_context),
        Some(_) => Unresolvable::none(),
    };
    if !unresolvable.is_empty() {
        let message = crate::served::unresolvable(&unresolvable);
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(advisory(
            "staleness_unresolvable",
            message,
            unresolvable.items(),
        ));
    }
    // `evidence-stale` at `warn`: the cells, listed and never failing the gate.
    let lint = &gate_context.policy.lint;
    let warned_of = |rule: RuleId| {
        told.iter().filter(move |violation| {
            violation.rule() == Some(rule) && violation.level() == Some(Level::Warn)
        })
    };
    let would_degrade: Vec<&canon_gate::Violation> = warned_of(RuleId::EVIDENCE_STALE).collect();
    if !would_degrade.is_empty() {
        const LISTED: usize = 20;
        let total = would_degrade.len();
        let items: Vec<String> = would_degrade
            .iter()
            .take(LISTED)
            .map(|v| format!("{} — {}", v.subject, v.detail))
            .collect();
        let by = format!("{}: warn", RuleId::EVIDENCE_STALE);
        let message = if total > LISTED {
            format!(
                "{total} cell(s) are stale by commits ({by}), the first {LISTED} are listed — not failing the gate"
            )
        } else {
            format!("{total} cell(s) are stale by commits ({by}) — not failing the gate")
        };
        crate::say_raw!(
            json,
            "\nadvisory: {message}:\n{}\n",
            items
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory("stale_evidence", message, items));
    }
    let ci_run_warned: Vec<&canon_gate::Violation> = warned_of(RuleId::CI_RUN_STALE).collect();
    if !ci_run_warned.is_empty() {
        const LISTED: usize = 20;
        let total = ci_run_warned.len();
        let items: Vec<String> = ci_run_warned
            .iter()
            .take(LISTED)
            .map(|v| format!("{} — {}", v.subject, v.detail))
            .collect();
        let by = format!("{}: warn", RuleId::CI_RUN_STALE);
        let message = if total > LISTED {
            format!(
                "{total} ci-run staleness finding(s) ({by}), the first {LISTED} are listed — not failing the gate"
            )
        } else {
            format!("{total} ci-run staleness finding(s) ({by}) — not failing the gate")
        };
        crate::say_raw!(
            json,
            "\nadvisory: {message}:\n{}\n",
            items
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory("ci_run_stale", message, items));
    }
    advisories.extend(test_target_advisories(&gate_context, json, &ours));
    // `proof-level` at `warn`: one advisory per scenario whose newest evidence proves less than its `@proof` tag, never failing the gate.
    for cell in warned_of(RuleId::PROOF_LEVEL) {
        let reason = cell.reason.as_deref().unwrap_or("proof_missing");
        let message = format!(
            "{} — {reason} ({}: warn) — not failing the gate",
            cell.subject,
            RuleId::PROOF_LEVEL
        );
        crate::say_raw!(json, "\nadvisory: {message}:\n  {}\n", cell.detail);
        advisories.push(advisory(
            "proof_missing",
            message,
            vec![cell.detail.clone()],
        ));
    }
    for adv in canon_gate::risk::collect_advisories(&gate_context)
        .into_iter()
        .filter(|adv| ours(&adv.subject))
    {
        let detail = crate::served::risk_detail(adv.rule, &adv.subject, adv.detail);
        // The advisory of the policy's approval has the policy's file for its subject.
        let subject = if adv.subject == canon_model::paths::POLICY_FILE {
            crate::served::or(canon_model::paths::POLICY_FILE, "the policy")
        } else {
            &adv.subject
        };
        let message = format!("{subject} — {detail} — not failing the gate");
        crate::say_raw!(json, "\nadvisory: [{}] {message}\n", adv.rule);
        advisories.push(advisory(adv.rule, message, vec![detail]));
    }
    if let Some(summary) = canon_gate::binding_summary(&gate_context).filter(|_| scope.is_none()) {
        // a `hint` is for `--json` alone
        if summary.level != canon_gate::lint::Level::Hint {
            crate::say_raw!(json, "{}", format_binding_summary(&summary));
        }
        let gaps = warned_gaps(&summary)
            .into_iter()
            .map(|gap| format!("{} — {}", gap.scenario_id.as_str(), gap.detail()))
            .collect();
        advisories.push(advisory(
            "evidence_binding",
            format!(
                "experimental evidence binding, requires {}",
                summary.required.as_str()
            ),
            gaps,
        ));
    }
    let closed_lines = if scope.is_none() {
        crate::set_aside::lines(&gate_context)
    } else {
        Vec::new()
    };
    if !closed_lines.is_empty() {
        crate::say_raw!(
            json,
            "\nadvisory: {} closed change line(s) — not failing the gate:\n{}\n",
            closed_lines.len(),
            closed_lines
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory(
            "closed_change",
            format!(
                "{} closed change line(s) — not failing the gate",
                closed_lines.len()
            ),
            closed_lines,
        ));
    }
    if let Some(mut review) = canon_gate::review_advisories(&gate_context) {
        review.retain(|waived| ours(&waived.violation.subject));
        crate::say_raw!(json, "{}", format_review_advisories(&review));
        if !review.is_empty() {
            advisories.push(advisory(
                "review_waivers",
                format!(
                    "{} waived review gap(s) — not failing the gate",
                    review.len()
                ),
                review
                    .iter()
                    .map(|waived| crate::served::gate_said(waived.line()))
                    .collect(),
            ));
        }
    }
    let mut accepted = canon_gate::acceptance::accepted_divergences(&gate_context);
    accepted.retain(|gap| ours(gap.scenario_id.as_str()));
    if !accepted.is_empty() {
        let lines: Vec<String> = accepted
            .iter()
            .map(canon_gate::acceptance::Acceptance::line)
            .collect();
        crate::say_raw!(json, "{}", format_accepted_divergences(&lines));
        advisories.push(advisory(
            "accepted_divergence",
            format!(
                "{} divergent scenario(s) accepted as known gaps — not failing the gate",
                lines.len()
            ),
            lines,
        ));
    }
    if let Some(note) = canon_gate::review_gate::unmigrated_review_note(&gate_context)
        .filter(|_| scope.is_none())
        .map(crate::served::gate_said)
    {
        crate::say_raw!(json, "\nadvisory: {}\n", note);
        advisories.push(advisory("unmigrated_review", note, Vec::new()));
    }
    // Only a plain check says what it left out: `--change` and `--diff` name what the caller wanted judged.
    if diff.is_none() && change.is_none() && scope.is_none() {
        let unjudged = crate::workflow::commands::unjudged_unsettled(&repo, &gate_context);
        if !unjudged.is_empty() {
            let named: Vec<String> = unjudged
                .iter()
                .take(5)
                .map(|change| change.as_str().to_string())
                .collect();
            let message = format!(
                "{} change(s) with unsettled workflow steps were not judged ({}{}); `canon gate check --change <id>` judges one",
                unjudged.len(),
                named.join(", "),
                if unjudged.len() > named.len() {
                    ", …"
                } else {
                    ""
                }
            );
            crate::say_raw!(json, "\nadvisory: {}\n", message);
            advisories.push(advisory("unjudged_workflows", message, named));
        }
    }
    // An approved brief edited since (0.62.2): the approval holds, and the check says what changed. A pull request hears it
    // of its own changes only.
    let mut carried = crate::brief::carried_in(&repo, &gate_context);
    carried.retain(|carried| ours(&carried.note.subject));
    if !carried.is_empty() {
        crate::brief::say_carried("canon gate check", &carried);
        advisories.push(advisory(
            "approval_carried",
            format!(
                "{} approved brief(s) edited since their approval — not failing the gate",
                carried.len()
            ),
            carried.into_iter().map(|carried| carried.line).collect(),
        ));
    }
    let overrides = if scope.is_none() {
        crate::brief::override_lines(&gate_context)
    } else {
        Vec::new()
    };
    crate::say_raw!(json, "{}", format_brief_overrides(&overrides));
    if !overrides.is_empty() {
        advisories.push(advisory("brief_overrides", format!("{} evidence record(s) attested before their brief was approved — not failing the gate", overrides.len()), overrides));
    }
    let mut unstored = canon_gate::unstored_attachments(&gate_context);
    unstored.retain(|attachment| ours(&attachment.subject));
    crate::say_raw!(json, "{}", format_unstored_attachments(&unstored));
    if !unstored.is_empty() {
        advisories.push(advisory(
            "unstored_attachments",
            format!("{} bound file(s) not in the artifact store; run `canon artifacts store` to store them", unstored.len()),
            unstored
                .iter()
                .map(|attachment| crate::served::gate_said(attachment.line()))
                .collect(),
        ));
    }
    // 0.58a F3: ALCOA+ Original, Complete, and Consistent summary.
    let judged_evidence = |record: &EvidenceRecord| {
        scope
            .as_ref()
            .is_none_or(|scope| scope.holds_evidence(record))
    };
    let alcoa_raw = canon_gate::alcoa::summarize(&gate_context, judged_evidence, ours);
    crate::say_raw!(
        json,
        "\nalcoa+: original(report-bound={}, artifact-only={}, no-bound-source={}, no-digest={}) complete(verified={}/{}, unverified={})\n",
        alcoa_raw.original.report_bound,
        alcoa_raw.original.artifact_only,
        alcoa_raw.original.no_bound_source,
        alcoa_raw.original.no_digest,
        alcoa_raw
            .complete
            .total_scenarios
            .saturating_sub(alcoa_raw.complete.unverified_scenarios),
        alcoa_raw.complete.total_scenarios,
        alcoa_raw.complete.unverified_scenarios,
    );
    if !alcoa_raw.inconsistent.is_empty() {
        let items: Vec<String> = alcoa_raw
            .inconsistent
            .iter()
            .map(|item| {
                format!(
                    "evidence-inconsistent {} ({}, role={}) on code tree {}: {:?} -> {:?}",
                    item.subject,
                    item.judgment_kind.as_str(),
                    item.role.as_deref().unwrap_or("any"),
                    item.code_tree,
                    item.previous,
                    item.latest
                )
            })
            .collect();
        let message = format!(
            "{} evidence-inconsistent judgment flip(s) on the same code tree — not failing the gate",
            items.len()
        );
        crate::say_raw!(
            json,
            "\nadvisory: {message}:\n{}\n",
            items
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory("evidence-inconsistent", message, items));
    }
    let alcoa = GateAlcoaSummary {
        original: GateAlcoaOriginal {
            report_bound: alcoa_raw.original.report_bound,
            artifact_only: alcoa_raw.original.artifact_only,
            no_bound_source: alcoa_raw.original.no_bound_source,
            no_digest: alcoa_raw.original.no_digest,
        },
        complete: GateAlcoaComplete {
            total_scenarios: alcoa_raw.complete.total_scenarios,
            unverified_scenarios: alcoa_raw.complete.unverified_scenarios,
            spec_coverage_configured: alcoa_raw.complete.spec_coverage_configured,
        },
        inconsistent: alcoa_raw.inconsistent.len(),
    };
    // Asked last: every rule of the check has judged by now.
    let passed_over: Vec<GatePassedOver> = gate_context
        .softened(ours)
        .into_iter()
        .map(|(rule, count)| GatePassedOver {
            rule: rule.as_str(),
            count,
        })
        .collect();
    crate::say_raw!(json, "{}", format_passed_over(&passed_over));
    let lowered = lowered(lint);
    crate::say_raw!(json, "{}", format_lowered(&lowered));
    let clean = report.is_clean();
    let violations: Vec<GateViolation> = report.violations.into_iter().map(violation_row).collect();
    let count = violations.len();
    let verdict = if !reasons.is_empty() {
        Verdict::Unverifiable
    } else if clean {
        Verdict::Pass
    } else {
        Verdict::Fail
    };
    let removed_properties: Vec<GateRemovedProperty> = formal_changes
        .removed_properties
        .into_iter()
        .map(|item| GateRemovedProperty {
            subject: item.subject,
            role: item.role,
            model_path: item.model_path,
            property: item.property,
        })
        .collect();
    let added_assumptions: Vec<GateAddedAssumption> = formal_changes
        .added_assumptions
        .into_iter()
        .map(|item| GateAddedAssumption {
            subject: item.subject,
            role: item.role,
            model_path: item.model_path,
            property: item.property,
            assumption: item.assumption,
        })
        .collect();
    let mut data = GateCheckReport {
        clean: clean && reasons.is_empty(),
        unverifiable: (verdict == Verdict::Unverifiable).then_some(true),
        asked: GateAsked::of(asked_for.as_ref(), verdict, reasons),
        removed_properties,
        added_assumptions,
        violations,
        warnings: (advisory_mode.is_some() || !told.is_empty())
            .then(|| warned.into_iter().chain(told).map(violation_row).collect()),
        passed_over,
        lowered,
        advisory_mode,
        waived_requirements,
        trigger_claims,
        advisories,
        alcoa,
        records_missing: missing.map(|missing| missing.told),
        stale_evidence,
    };
    if let Some(asked) = &data.asked {
        crate::say_raw!(json, "\nverdict: {}\n", asked.verdict.as_str());
    }
    let unread = data
        .asked
        .as_ref()
        .filter(|asked| asked.verdict == Verdict::Unverifiable)
        .map(|asked| unread_failure(&asked.reasons));
    let failure = if unread.is_some() {
        unread
    } else if unverifiable {
        // Nothing was examined: a vacuous pass must not read as clean (D3).
        if let Some(asked) = &mut data.asked {
            asked.verdict = Verdict::Unverifiable;
        }
        data.clean = false;
        data.unverifiable = Some(true);
        Some(crate::coverage::unverifiable_error(
            "canon gate check",
            "no scenario, subject, change or evidence record",
            "run `canon inventory sync` after authoring specs, or `canon context` to see what can be authored, then run `canon gate check` again",
        ))
    } else if clean {
        None
    } else {
        Some(red(count))
    };
    Answer {
        reads,
        ..Answer::of(failure, data, coverage.meta())
    }
}

/// What a check does with each violation it found.
struct Judgement {
    advisory_mode: Option<GateAdvisoryMode>,
    /// The process problems advisory mode lets pass.
    warned: Vec<Violation>,
    /// What the rules below `error` say, which fails nothing.
    told: Vec<Violation>,
    /// What fails the check.
    report: GateReport,
}

/// What a rule below `error` says fails nothing (0.73). Advisory mode (0.62) comes last: a process problem is a warning
/// until the mode's date; everything else fails as ever.
fn under_mode(
    mode: &crate::advisory::Mode,
    now: DateTime<Utc>,
    found: Vec<Violation>,
) -> Judgement {
    let is_softened = matches!(mode, crate::advisory::Mode::On(_));
    let (failing, told): (Vec<_>, Vec<_>) = found
        .into_iter()
        .partition(|violation| violation.blocks() && !(is_softened && violation.is_process()));
    let (warned, told): (Vec<_>, Vec<_>) = told.into_iter().partition(Violation::blocks);
    let warned: Vec<Violation> = warned.into_iter().map(Violation::lowered).collect();
    let advisory_mode = match mode {
        crate::advisory::Mode::On(on) => Some(GateAdvisoryMode {
            until: on.until.to_string(),
            reason: on.reason.clone(),
            warned: warned.len(),
            ending: on.ending(now, warned.iter().map(Violation::line)),
        }),
        _ => None,
    };
    Judgement {
        advisory_mode,
        warned,
        told,
        report: GateReport::from_violations(failing),
    }
}

/// The failure of a check that `count` violations hold up.
fn red(count: usize) -> CliError {
    crate::cli_error::failed("GATE_CHECK_FAILED", format!("{count} violation(s)")).hint(
        atip::Hint::text(
            "fix each violation named in data.violations, then run `canon gate check` again",
        ),
    )
}

/// The answer for a pull request no change is linked to: `raised`, the triggers of its range, is all there is to judge.
fn answer_unlinked(
    repo: &Path,
    asked: &PullRequest,
    raised: Vec<Violation>,
    missing: Option<crate::missing::Missing>,
    json: bool,
) -> Answer {
    let records_missing = missing.map(|missing| missing.told);
    // no file with no scenario is of a pull request with no change
    let advisories: Vec<GateAdvisory> = crate::gate::stubs::judge(repo, None, false)
        .untold
        .into_iter()
        .collect();
    for untold in &advisories {
        crate::say_raw!(json, "{}", format_untold_stubs(untold));
    }
    if raised.is_empty() {
        let data = GateCheckReport {
            clean: true,
            asked: GateAsked::of(Some(asked), Verdict::None, Vec::new()),
            records_missing,
            advisories,
            ..GateCheckReport::default()
        };
        return Answer::of(None, data, serde_json::Value::Null);
    }
    let now = Utc::now();
    // no rule reaches a trigger no change answers, so nothing is told below `error`
    let Judgement {
        advisory_mode,
        warned,
        report,
        ..
    } = under_mode(&crate::advisory::mode(repo, now), now, raised);
    if let Some(mode) = &advisory_mode {
        crate::say_raw!(json, "{}", format_advisory_mode(mode, &warned));
    }
    crate::say_raw!(json, "{}", format_gate_report(&report));
    let violations: Vec<GateViolation> = report.violations.into_iter().map(violation_row).collect();
    let failure = (!violations.is_empty()).then(|| red(violations.len()));
    let verdict = match &failure {
        Some(_) => Verdict::Fail,
        None => Verdict::None,
    };
    crate::say_raw!(json, "\nverdict: {}\n", verdict.as_str());
    let data = GateCheckReport {
        clean: failure.is_none(),
        asked: GateAsked::of(Some(asked), verdict, Vec::new()),
        violations,
        warnings: advisory_mode
            .is_some()
            .then(|| warned.into_iter().map(violation_row).collect()),
        advisory_mode,
        records_missing,
        advisories,
        ..GateCheckReport::default()
    };
    Answer::of(failure, data, serde_json::Value::Null)
}

/// The advisory of the feature files with no scenario that are of no change the check can tell, as a person reads it.
fn format_untold_stubs(untold: &GateAdvisory) -> String {
    let lines: String = untold
        .items
        .iter()
        .map(|name| format!("  {name}\n"))
        .collect();
    format!("\nadvisory: {}:\n{lines}", untold.message)
}

fn read_by(judged: Option<&Judged>) -> Reads {
    judged.map_or(Reads::Every, |_| Reads::Picked)
}

/// The clap parser of `--rev` of `gate check`: a full commit id, in lower case.
pub fn parse_commit(text: &str) -> Result<String, String> {
    code_commit::commit_id(text)
        .ok_or_else(|| "a full commit id is 40 or 64 hexadecimal digits".to_string())
}

/// The failure of a check that could not read what it was asked about, because of `reasons`.
fn unread_failure(reasons: &[String]) -> CliError {
    let message = format!(
        "`canon gate check` cannot say whether this holds: {}",
        reasons.join("; ")
    );
    crate::cli_error::failed("UNVERIFIABLE", message).hint(atip::Hint::text(crate::served::or(
        "bring the commit or the record named to where canon reads it, then run `canon gate check` again; nothing was judged as passing",
        "name a commit the server has, or have whoever runs the server restore the record named, then run `canon gate check` again; nothing was judged as passing",
    )))
}

/// The answer of a check that stops before it judges, because of `reasons`.
fn unverifiable_check(asked: Option<&PullRequest>, reasons: Vec<String>, json: bool) -> Answer {
    for reason in &reasons {
        crate::say_raw!(json, "canon gate check: unverifiable — {reason}\n");
    }
    let failure = unread_failure(&reasons);
    let data = GateCheckReport {
        unverifiable: Some(true),
        asked: GateAsked::of(asked, Verdict::Unverifiable, reasons),
        ..GateCheckReport::default()
    };
    Answer::of(Some(failure), data, serde_json::Value::Null)
}

/// Like [`unverifiable_check`], with a caller-specific actionable hint.
fn unverifiable_check_with_hint(
    asked: Option<&PullRequest>,
    reasons: Vec<String>,
    hint: &str,
    json: bool,
) -> Answer {
    for reason in &reasons {
        crate::say_raw!(json, "canon gate check: unverifiable — {reason}\n");
    }
    let message = format!(
        "`canon gate check` cannot say whether this holds: {}",
        reasons.join("; ")
    );
    let failure = crate::cli_error::failed("UNVERIFIABLE", message).hint(atip::Hint::text(hint));
    let data = GateCheckReport {
        unverifiable: Some(true),
        asked: GateAsked::of(asked, Verdict::Unverifiable, reasons),
        ..GateCheckReport::default()
    };
    Answer::of(Some(failure), data, serde_json::Value::Null)
}

/// The answer when records are missing since a server's git host was put back and one of them belongs to what is judged:
/// no verdict, whatever the records that are left say.
fn stopped_by_missing(
    asked: Option<&PullRequest>,
    missing: &crate::missing::Missing,
    judged: Option<&[ChangeId]>,
) -> Answer {
    let reason = missing.reason(judged);
    let data = GateCheckReport {
        unverifiable: Some(true),
        asked: GateAsked::of(asked, Verdict::Unverifiable, vec![reason.clone()]),
        records_missing: Some(missing.told.clone()),
        ..GateCheckReport::default()
    };
    let failure = crate::cli_error::failed("UNVERIFIABLE", reason).hint(atip::Hint::text(
        "run `canon records missing` for the list, and have the marked records written again; the gate judges again once the server's operator has ended it",
    ));
    Answer::of(Some(failure), data, serde_json::Value::Null)
}

/// What the gate looked at: the configured spec roots with the scenarios
/// each holds, and the subjects, changes and evidence it joined; with a
/// `scope`, those that belong to it.
fn gate_coverage(
    repo: &Path,
    gate: &canon_gate::GateContext,
    scope: Option<&Scope>,
) -> crate::coverage::Coverage {
    let ours = |id: &str| scope.is_none_or(|scope| scope.holds(id));
    let scenarios: Vec<&canon_model::Scenario> = gate
        .scenarios
        .iter()
        .filter(|scenario| ours(scenario.scenario_id.as_str()))
        .collect();
    let evidence = gate.evidence.iter().chain(&gate.audits);
    let mut coverage = crate::coverage::Coverage::new();
    match crate::inventory::load_spec_roots(&repo.join("canon.yaml")) {
        Ok(roots) => {
            for root in roots {
                let scenarios = scenarios.iter().filter(|s| s.project_id == root.id).count();
                coverage.root(
                    root.id.as_str(),
                    root.root
                        .strip_prefix(repo)
                        .unwrap_or(&root.root)
                        .display()
                        .to_string(),
                    scenarios,
                );
            }
        }
        Err(err) => {
            coverage.skip("specs.roots", err.to_string());
        }
    }
    coverage
        .count("scenarios", scenarios.len())
        .count(
            "subjects",
            gate.subjects
                .iter()
                .filter(|subject| ours(subject.subject_id.as_str()))
                .count(),
        )
        .count(
            "changes",
            gate.changes
                .iter()
                .filter(|change| scope.is_none_or(|scope| scope.holds_change(&change.change_id)))
                .count(),
        )
        .count(
            "evidence",
            evidence
                .filter(|record| scope.is_none_or(|scope| scope.holds_evidence(record)))
                .count(),
        );
    coverage
}

/// Extract `milestone_id -> Option<target>` from a raw roadmap JSON document.
fn parse_roadmap_targets(raw: &str) -> Option<BTreeMap<String, Option<String>>> {
    let doc: Value = serde_json::from_str(raw).ok()?;
    let milestones = doc.get("milestones")?.as_array()?;
    let mut targets = BTreeMap::new();
    for entry in milestones {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let Some(id) = obj.get("id").and_then(Value::as_str) else {
            continue;
        };
        let target = obj
            .get("target")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        targets.insert(id.to_string(), target);
    }
    Some(targets)
}

/// Latest target date recorded by a `milestone_event` (`target_set`, `target_slipped`, or `target_pulled_in`) per milestone.
fn latest_event_targets(repo: &Path) -> BTreeMap<String, NaiveDate> {
    let Ok(read) = GitTier::new(repo.join(paths::LEDGER_DIR))
        .read_shared(&TierQuery::kind(RecordKind::MilestoneEvent))
    else {
        return BTreeMap::new();
    };
    let mut by_milestone: BTreeMap<String, Vec<MilestoneEvent>> = BTreeMap::new();
    for record in &read.records {
        if let Ok(event) = MilestoneEvent::deserialize(&record.0) {
            by_milestone
                .entry(event.milestone_id.clone())
                .or_default()
                .push(event);
        }
    }
    let mut latest = BTreeMap::new();
    for (id, mut events) in by_milestone {
        events.sort_by_key(MilestoneEvent::place);
        for event in &events {
            match &event.content {
                MilestoneContent::TargetSet { target, .. } => {
                    latest.insert(id.clone(), *target);
                }
                MilestoneContent::TargetSlipped { to, .. }
                | MilestoneContent::TargetPulledIn { to, .. } => {
                    latest.insert(id.clone(), *to);
                }
                MilestoneContent::HealthDeclared { .. } => {}
            }
        }
    }
    latest
}

/// Detect milestone `target` edits across `range` that lack a matching `milestone_event` record.
fn milestone_target_diff_violations(repo: &Path, range: &str) -> Result<Vec<Violation>, CliError> {
    let roadmap_rel = match crate::roadmap::load_effective_roadmap_section(repo)? {
        Some(sec) => sec.path,
        None => PathBuf::from("spec/roadmap.json"),
    };
    let rel_str = crate::roadmap::normalize_rel_str(&roadmap_rel);
    let ends = crate::gate_diff::ends(repo, range)?;

    let mut objects = crate::cat_file::CatFile::spawn(repo)
        .map_err(|error| crate::read_cause::repo_error(format!("git cannot be run: {error}")))?;
    let base_raw = match objects
        .read(&format!("{}:./{rel_str}", ends.base))
        .map_err(|error| crate::change_read::read_failed(&rel_str, &error))?
    {
        Some((_, bytes)) => match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return Ok(Vec::new()),
        },
        None => return Ok(Vec::new()),
    };

    let head_raw = match ends.head.as_deref() {
        Some(head_commit) => match objects
            .read(&format!("{head_commit}:./{rel_str}"))
            .map_err(|error| crate::change_read::read_failed(&rel_str, &error))?
        {
            Some((_, bytes)) => match String::from_utf8(bytes) {
                Ok(text) => text,
                Err(_) => return Ok(Vec::new()),
            },
            None => return Ok(Vec::new()),
        },
        None => match crate::roadmap::contained_text(repo, &roadmap_rel) {
            Ok(Some(Ok(text))) => text,
            _ => return Ok(Vec::new()),
        },
    };

    let (Some(base_targets), Some(head_targets)) = (
        parse_roadmap_targets(&base_raw),
        parse_roadmap_targets(&head_raw),
    ) else {
        return Ok(Vec::new());
    };

    let mut changed = Vec::new();
    for (id, base_target) in &base_targets {
        let Some(head_target) = head_targets.get(id) else {
            continue;
        };
        if base_target != head_target {
            changed.push((id.as_str(), base_target.as_deref(), head_target.as_deref()));
        }
    }
    if changed.is_empty() {
        return Ok(Vec::new());
    }

    let event_targets = latest_event_targets(repo);
    let mut violations = Vec::new();
    for (id, old_target, new_target) in changed {
        let matched = new_target
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            .is_some_and(|new_date| event_targets.get(id).copied() == Some(new_date));
        if matched {
            continue;
        }
        let old_desc = old_target.unwrap_or("<none>");
        let detail = if let Some(new_str) = new_target {
            format!(
                "MILESTONE_TARGET_UNEXPLAINED: milestone `{id}` target changed from {old_desc} to \
                 {new_str} without a matching milestone_event; run \
                 `canon milestones reschedule {id} --target {new_str} --reason \"<why>\"`"
            )
        } else {
            format!(
                "MILESTONE_TARGET_UNEXPLAINED: milestone `{id}` target was removed (was {old_desc}) \
                 without a matching milestone_event"
            )
        };
        violations.push(
            Violation::new(FailureClass::UncoveredCell, id, detail)
                .with_reason("MILESTONE_TARGET_UNEXPLAINED"),
        );
    }
    Ok(violations)
}
