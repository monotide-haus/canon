//! `canon briefs check`, `canon briefs get` and its `--body`: the reports and their output.

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::lint::Level;
use canon_ingest::contract::ContractChanges;
use canon_model::ChangeId;
use canon_store::snapshot::Snapshot;
use schemars::JsonSchema;
use serde::Serialize;

use crate::advisory::Tolerance;
use crate::brief_check::load::{Checked, Phase, check_one, lint_of, rel, resolve_change};
use crate::brief_check::structure::excerpt;
use crate::brief_check::{
    CODE_CITATION_RULE, Counts, EXIT_BLOCKERS, Evaluation, Finding, REPLACED_RULE, Waiver,
};
use crate::brief_template::{guidance, heading_of};
use crate::brief_words::Words;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::json_out::Report;

// ───────────────────────────── commands ─────────────────────────────

fn fail(command: &str, json: bool, error: &CliError) -> u8 {
    error.emit(command, json)
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
/// The `briefs check` report: the verdict over one change brief.
pub struct BriefCheckReport<'a> {
    change: &'a str,
    brief: &'a str,
    language: &'a str,
    language_source: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    language_note: Option<&'a str>,
    phase: Phase,
    legacy: bool,
    /// The brief is in the format canon 0.30 and earlier wrote; `canon migrate` rewrites it.
    old_format: bool,
    approved: bool,
    counts: Counts,
    findings: &'a [Finding],
    waivers: &'a [Waiver],
}

impl Report for BriefCheckReport<'_> {
    /// 2.0 (0.73): a finding and a waiver have a `level`, and no `severity`; a finding says whether it is `fixed`.
    const SCHEMA_VERSION: &'static str = "2.0";
}

/// `canon briefs check [--change <slug>] [--json]`.
pub fn run_check(repo: &Path, change: Option<&ChangeId>, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    let mut tolerance = Tolerance::levels_only(&repo);
    let checked = match Words::read(&repo)
        .and_then(|words| check_one(&repo, change, &words, None, &mut tolerance))
    {
        Ok((checked, _)) => checked,
        Err(e) => return fail("canon briefs check", json, &e),
    };
    tolerance.say("canon briefs check");
    let ev = &checked.evaluation;
    let counts = ev.counts();
    if json {
        let body = BriefCheckReport {
            change: checked.change.as_str(),
            brief: &checked.brief,
            language: &checked.language.tag,
            language_source: checked.language_source.as_str(),
            language_note: checked.language_note.as_deref(),
            phase: checked.phase,
            legacy: ev.legacy,
            old_format: ev.old_format,
            approved: ev.approval.approved(),
            counts,
            findings: &ev.findings,
            waivers: &ev.waivers,
        };
        if counts.blockers > 0 {
            // The failure keeps the report in `data`.
            let error = crate::cli_error::refused(
                "BRIEF_CHECK_FAILED",
                format!("{} blocker(s) in {}", counts.blockers, checked.brief),
            )
            .reason("BLOCKERS")
            .hint(atip::Hint::text(format!(
                "fix each blocker in `findings`{}, then run `canon briefs check` again",
                crate::served::within(&checked.brief)
            )));
            return error.emit_with_data("canon briefs check", true, &body);
        }
        crate::json_out::data("briefs check", &body);
    } else {
        println!(
            "canon briefs check: {} — {} blocker(s), {} advisory(ies)",
            checked.brief, counts.blockers, counts.advisories
        );
        println!("  language: {}", checked.resolved().describe());
        if checked.phase == Phase::Unknown {
            println!("  note: the ledger cannot be read, so the flow-coverage rules were skipped");
        }
        for f in ev.findings.iter().filter(|f| f.level >= Level::Warn) {
            let section = f.section.as_deref().map_or_default(|s| format!(" [{s}]"));
            println!(
                "  {} {}{section} line {}: {}{}",
                f.level,
                f.rule,
                f.line,
                f.excerpt,
                if f.fixed { " (takes no level)" } else { "" }
            );
            println!("    hint: {}", f.hint);
        }
        if counts.info > 0 {
            let mut per_rule: BTreeMap<&str, usize> = BTreeMap::new();
            for f in ev.findings.iter().filter(|f| f.level == Level::Info) {
                *per_rule.entry(&f.rule).or_default() += 1;
            }
            let listed: Vec<String> = per_rule
                .iter()
                .map(|(rule, count)| format!("{rule} {count}"))
                .collect();
            println!("  info: {}", listed.join(", "));
        }
        for w in &ev.waivers {
            let level = w.level;
            let state = if w.applied {
                "waived"
            } else {
                "waiver matches nothing"
            };
            let only = w
                .match_text
                .as_ref()
                .map_or_default(|m| format!(" match \"{m}\""));
            println!(
                "  {state}: {level} {} [{}]{only} line {} — \"{}\"",
                w.rule, w.section, w.line, w.reason
            );
        }
    }
    if counts.blockers > 0 {
        EXIT_BLOCKERS
    } else {
        0
    }
}

/// One next step of `canon briefs get`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Step {
    step: &'static str,
    why: String,
}

/// The `approve` step: `fresh` when the brief was never approved, the
/// re-approval when its contract changed after the approval (0.19 D3, 0.62).
fn approve_step(ev: &Evaluation, fresh: &str) -> Step {
    let why = if let crate::brief::Approval::Changed { changes, .. } = &ev.approval {
        let named = changes
            .as_ref()
            .map_or_default(|changes| format!(": {changes}"));
        format!(
            "the brief changed after its approval ({}{named}); show the human the changed brief (`canon briefs get --body`), ask them, and record their explicit approval with `canon briefs approve --relayed-via <the question tool> --relay-ref <source>` (or they approve {page})",
            crate::brief::CHANGED_CODE,
            page = crate::served::approval_place()
        )
    } else {
        format!(
            "{fresh}; show the human the brief (`canon briefs get --body`), ask them, and on their explicit approval record it with `canon briefs approve --approver <their name> --note \"<their words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>` (or they approve {page}); never unset your role to run it",
            page = crate::served::approval_place()
        )
    };
    Step {
        step: "approve",
        why,
    }
}

/// The next one to three steps for `ev` (module doc). `delegated` are the steps a standing delegation gives (0.46, [`crate::delegation::steps`]): they
/// come before the human's `approve`, which stays after them because a human may answer for the brief as well.
fn next_steps(ev: &Evaluation, delegated: Vec<Step>) -> Vec<Step> {
    let mut steps = Vec::new();
    if ev.old_format {
        steps.push(Step {
            step: "migrate",
            why: crate::served::or(
                "the brief is in the format canon 0.30 and earlier wrote; `canon migrate` previews the rewrite and writes nothing, and re-binding an approval takes the human's explicit answer (`--commit --relayed-via <the question tool> --relay-ref <source>` records it, or the human runs `--commit`)",
                "the brief is in the format canon 0.30 and earlier wrote; rewrite it with `## ` headings and save it with `canon texts put`, and the human answers it again",
            )
            .to_string(),
        });
        return steps;
    }
    if ev.legacy {
        if !ev.approval.approved() {
            steps.push(approve_step(
                ev,
                "the brief has no `Approved:` line; the human answers it",
            ));
        }
        return steps;
    }
    let structural = ev.blocked_by(&[
        "brief.stray-heading",
        "brief.section-missing",
        "brief.section-duplicate",
        "brief.section-order",
        "brief.placeholder",
        "brief.flow-no-steps",
        "brief.waiver-invalid",
        "brief.frontmatter-invalid",
        "brief.chore-section",
        "brief.chore-category",
        "brief.chore-empty",
        "brief.fix-empty",
    ]);
    let cited = ev.findings.iter().any(|f| {
        f.level.blocks()
            && [
                "brief.design-ref",
                "brief.conditional-ref",
                "brief.module-place",
                "brief.imports",
            ]
            .contains(&f.rule.as_str())
    });
    if structural || cited {
        let mut why = Vec::new();
        if structural {
            why.push(
                "sections are missing, out of order or still hold the template's placeholders",
            );
        }
        if cited {
            why.push("the brief does not cite the design, module or imported code the repo requires (`briefs.require_refs`)");
        }
        steps.push(Step {
            step: "shape",
            why: why.join("; "),
        });
    }
    if ev.open_questions > 0 {
        steps.push(Step {
            step: "clarify",
            why: format!(
                "{} line(s) under the questions section are still open",
                ev.open_questions
            ),
        });
    }
    if ev.blocked_by(&["brief.flow-duplicate-id", "brief.detail-mismatch"]) {
        steps.push(Step {
            step: "harden",
            why: "the step detail does not match the flow's step ids".to_string(),
        });
    }
    if ev.blocked_by(&["brief.flow-uncovered", "brief.flow-no-failure"]) {
        steps.push(Step {
            step: "align",
            why: "a flow step has no scenario, or no failure scenario".to_string(),
        });
    }
    if ev.blocked_by(&[CODE_CITATION_RULE]) {
        steps.push(Step {
            step: "polish",
            why: "the brief cites code, which blocks its approval: say the behavior instead, or list a name the user types or reads on a `User names:` line".to_string(),
        });
    } else if ev
        .findings
        .iter()
        .any(|f| f.level >= Level::Warn && f.rule.starts_with("prose."))
    {
        steps.push(Step {
            step: "polish",
            why: "prose advisories remain in the brief".to_string(),
        });
    }
    if crate::brief_approve::approval_blockers(&ev.findings).is_empty() && !ev.approval.approved() {
        steps.extend(delegated);
        steps.push(approve_step(ev, "no blockers; the human answers the brief"));
    }
    steps.truncate(3);
    steps
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
/// The `briefs get` report: the brief's state and the next steps.
pub struct BriefShowReport<'a> {
    /// The item's id: the change's slug.
    id: &'a str,
    change: &'a str,
    brief: &'a str,
    state: &'static str,
    /// Set when the brief's contract changed after its approval: the kind and the sections that differ (0.62). With
    /// `state` `approved` the approval holds past them (0.62.2).
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_contract: Option<&'a ContractChanges>,
    /// Set instead when the approval is a record of canon 0.61 whose text cannot be recovered.
    #[serde(skip_serializing_if = "Option::is_none")]
    unrecoverable: Option<&'static str>,
    counts: Counts,
    /// The sections that hold nothing yet, each with its guidance in the brief's language.
    empty_sections: Vec<EmptySection>,
    next: Vec<Step>,
    /// Set when an agent recorded the brief's approval for the human (0.32).
    #[serde(skip_serializing_if = "Option::is_none")]
    relay: Option<canon_model::ApprovalRelay>,
    /// Set when the brief's approval was given under the policy's delegation (0.46): who delegated, the role and actor that approved, the policy, and the plan review or the own reading it rests on.
    #[serde(skip_serializing_if = "Option::is_none")]
    approval: Option<ApprovalView>,
    /// One entry per valid `delegation:` entry of the policy (0.46): the role it gives the approval to, what it requires, whether the brief may be approved under it now, why not, and the plan review read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    delegation: Vec<crate::delegation::Entry>,
}

/// How the brief's approval was given, when not by a human's own answer or a relay of it (0.46).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalView {
    delegation: crate::delegation::ApprovalDelegation,
}

/// What a standing delegation says about the brief just checked: the steps it gives, and an entry per valid policy entry. Nothing without an
/// entry (the ledger is not read), and no steps for a brief that is approved, has blockers or is in an old format.
fn delegation_view(
    repo: &Path,
    checked: &Checked,
    records: &Snapshot,
) -> (Vec<Step>, Vec<crate::delegation::Entry>) {
    let standing = crate::delegation::Standing::read(repo);
    if standing.declared.grants.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let ev = &checked.evaluation;
    let loaded;
    let ctx = match &checked.ledger {
        // `load_context` refuses a `canon.yaml` that sets no usable storage; the ledger at hand answers under the same rule.
        Some(ctx) if crate::gate::checked_ctx(repo).is_ok() => ctx,
        Some(_) => return (Vec::new(), Vec::new()),
        None => {
            let Ok(ctx) = crate::delegation::load_context_over(repo, records.clone()) else {
                return (Vec::new(), Vec::new());
            };
            loaded = ctx;
            &loaded
        }
    };
    let Some(facts) = crate::delegation::facts_of(ctx, &checked.change, &checked.brief) else {
        return (Vec::new(), Vec::new());
    };
    let entries = crate::delegation::entries(ctx, &standing, &checked.change, &facts);
    let waiting = !ev.approval.approved()
        && !ev.old_format
        && !ev.legacy
        && crate::brief_approve::approval_blockers(&ev.findings).is_empty();
    let steps = if waiting {
        // With an entry ready every step is an approval, whatever role the entry names; else the reviewer's is the plan review.
        let approves = entries.iter().any(|entry| entry.ready);
        crate::delegation::steps(ctx, &standing, &checked.change, &checked.brief)
            .into_iter()
            .map(|step| {
                let kind = match step.role {
                    Some(crate::role::Role::Reviewer) if !approves => "review",
                    Some(crate::role::Role::Planner) if !approves => "revise",
                    _ => "delegate",
                };
                Step {
                    step: kind,
                    why: format!("{} — {}", step.command, step.why),
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    (steps, entries)
}

/// The `briefs get --body` report: the brief file as it is and the digest an approval of it records.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefBodyReport<'a> {
    /// The item's id: the change's slug.
    id: &'a str,
    change: &'a str,
    brief: &'a str,
    /// The brief file's text, byte for byte.
    body: &'a str,
    /// The digest of the brief's contract (`sha256:<hex>`): what `canon briefs approve` records for this text.
    digest: &'a str,
}

impl Report for BriefBodyReport<'_> {
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// A section not yet written and what goes in it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EmptySection {
    key: String,
    /// The `##` heading the section is found by.
    heading: &'static str,
    guidance: &'static str,
}

impl Report for BriefShowReport<'_> {
    /// 1.3 (0.68): `editsSinceReview` of a `delegation` entry and of the approval's delegation.
    const SCHEMA_VERSION: &'static str = "1.3";
}

/// `canon briefs get --body [<change>] [--json]` (0.32): the brief file's
/// bytes as they are, then a last line `digest: sha256:<hex>` (a newline is
/// added first when the file does not end in one): what a human reads before
/// answering, and the digest `canon briefs approve` records for it. No file of
/// the work tree changes: the digest shown is noted in the git directory
/// (`shown.rs`).
pub fn run_body(repo: &Path, change: Option<&ChangeId>, json: bool) -> u8 {
    use std::io::Write;
    let repo = resolve_repo_root(repo);
    let (change, path) = match resolve_change(&repo, change) {
        Ok(found) => found,
        Err(e) => return fail("canon briefs get", json, &e),
    };
    let bytes = match canon_store::eio::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => {
            return fail(
                "canon briefs get",
                json,
                &crate::read_cause::brief_read_error(
                    &e,
                    format!("cannot read `{}`: {e}", rel(&repo, &path)),
                )
                .hint(atip::Hint::text(crate::served::operators(
                    "check that brief.md is a readable UTF-8 file, then run the command again",
                ))),
            );
        }
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return fail(
            "canon briefs get",
            json,
            &crate::cli_error::failed(
                "BRIEF_INVALID",
                format!("cannot read `{}`: it is not UTF-8", rel(&repo, &path)),
            )
            .reason("UNREADABLE")
            .hint(atip::Hint::text(crate::served::operators(
                "check that brief.md is a readable UTF-8 file, then run the command again",
            ))),
        );
    };
    let digest = match crate::brief_bind::bind(&repo, &text) {
        Ok((digest, _)) => digest,
        Err(e) => return fail("canon briefs get", json, &e),
    };
    let language = crate::brief_parts::language_of(&repo, &text);
    let unrecorded: Vec<(usize, String)> = crate::brief_parts::unrecorded(&text, &language)
        .iter()
        .map(|entry| (entry.line, excerpt(&entry.text)))
        .collect();
    crate::brief_parts::warn_unrecorded(
        &rel(&repo, &path),
        unrecorded.iter().map(|(line, text)| (*line, text.as_str())),
    );
    if let Some(note) = crate::delegation::edits_note(&repo, &change, &text) {
        crate::json_out::warn("BRIEF_EDITED_SINCE_REVIEW", note);
    }
    // What `briefs approve` and `reviews brief` take when they name no digest (0.62.3).
    let noted = crate::shown::record_brief(&repo, change.as_str(), &digest);
    if json {
        let brief = rel(&repo, &path);
        crate::json_out::data(
            "briefs get",
            &BriefBodyReport {
                id: change.as_str(),
                change: change.as_str(),
                brief: &brief,
                body: &text,
                digest: &digest,
            },
        );
        return 0;
    }
    let mut out = std::io::stdout().lock();
    let tail = if text.ends_with('\n') || text.is_empty() {
        ""
    } else {
        "\n"
    };
    // A short number finds a text noted or committed: where no note was kept, the line holds the whole digest.
    let line = if noted {
        crate::short::of_hash(&digest)
    } else {
        &digest
    };
    let _ = writeln!(out, "{text}{tail}digest: {line}");
    0
}

/// `canon briefs get [<change>] [--json]`: state and next steps.
pub fn run_next(repo: &Path, change: Option<&ChangeId>, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    crate::old_briefs::announce(&repo);
    let words = Words::read(&repo).unwrap_or_default();
    let (checked, scope) = match check_one(
        &repo,
        change,
        &words,
        Some(&lint_of(&repo)),
        &mut Tolerance::levels_only(&repo),
    ) {
        Ok(checked) => checked,
        Err(e) => return fail("canon briefs get", json, &e),
    };
    let ev = &checked.evaluation;
    let counts = ev.counts();
    let unrecorded = ev.findings.iter().filter(|f| f.rule == REPLACED_RULE);
    crate::brief_parts::warn_unrecorded(
        &checked.brief,
        unrecorded.map(|f| (f.line, f.excerpt.as_str())),
    );
    let changed = matches!(ev.approval, crate::brief::Approval::Changed { .. });
    let state = match (ev.legacy, ev.approval.approved(), counts.blockers) {
        _ if ev.old_format => "old-format",
        _ if changed => "changed-since-approval",
        (true, true, _) => "legacy-approved",
        (true, false, _) => "legacy",
        (false, true, _) => "approved",
        (false, false, 0) => "ready",
        (false, false, _) => "draft",
    };
    let (changed_contract, unrecoverable) = match &ev.approval {
        crate::brief::Approval::Changed {
            changes: Some(changes),
            ..
        }
        | crate::brief::Approval::Carried {
            changes: Some(changes),
            ..
        } => (Some(changes), None),
        crate::brief::Approval::Changed { changes: None, .. }
        | crate::brief::Approval::Carried { changes: None, .. } => {
            let shallow = crate::brief_bind::Judge::new(&repo, &checked.change)
                .is_ok_and(|judge| judge.shallow());
            (None, Some(crate::brief_bind::unrecoverable(shallow)))
        }
        _ => (None, None),
    };
    let (delegated_steps, delegation) = delegation_view(&repo, &checked, &scope.records);
    let mut next = next_steps(ev, delegated_steps);
    for step in &mut next {
        if matches!(
            step.step,
            "shape" | "clarify" | "harden" | "align" | "polish"
        ) {
            step.why.push_str(&crate::served::within(&checked.brief));
        }
    }
    let empty_sections: Vec<EmptySection> = ev
        .empty_sections
        .iter()
        .map(|key| EmptySection {
            key: key.clone(),
            heading: heading_of(key),
            guidance: guidance(&checked.language, key),
        })
        .collect();
    // Who gave the approval is what its record says: the `Approved:` line of the brief only shows it, and may be gone or edited.
    let (relay, delegated) = match (&ev.approval, &checked.approved_head) {
        (
            crate::brief::Approval::Bound { line }
            | crate::brief::Approval::Unbound { line }
            | crate::brief::Approval::Carried { line, .. }
            | crate::brief::Approval::Changed { line, .. },
            Some(head),
        ) => (
            head.relay.clone(),
            crate::brief::delegation_from_record(head, Some(line)),
        ),
        _ => (None, None),
    };
    if json {
        let approval = delegated.map(|delegation| ApprovalView { delegation });
        let body = BriefShowReport {
            id: checked.change.as_str(),
            change: checked.change.as_str(),
            brief: &checked.brief,
            state,
            changed_contract,
            unrecoverable,
            counts,
            empty_sections,
            next,
            relay,
            approval,
            delegation,
        };
        crate::json_out::data("briefs get", &body);
    } else {
        println!(
            "canon briefs get: {} — {state} ({} blocker(s), {} advisory(ies))",
            checked.brief, counts.blockers, counts.advisories
        );
        if let Some(changes) = changed_contract {
            println!("  changed: {changes}");
        }
        if let Some(why) = unrecoverable {
            println!("  changed: {why}");
        }
        if matches!(ev.approval, crate::brief::Approval::Carried { .. }) {
            println!(
                "  the approval holds; `canon briefs approve` binds it to the text as it is now"
            );
        }
        if let Some(relay) = &relay {
            println!("  approval: {}", crate::relay::describe(relay));
        }
        if let Some(delegated) = &delegated {
            println!("  approval: {}", crate::delegation::describe(delegated));
        }
        for entry in &delegation {
            println!(
                "  delegation: {} — {}",
                entry.to,
                entry.unmet.as_deref().map_or_else(
                    || {
                        entry.edits_since_review.as_ref().map_or_else(
                            || "ready".to_string(),
                            |edits| format!("ready, edited since its plan review: {edits}"),
                        )
                    },
                    |reason| format!("not ready ({reason})")
                )
            );
        }
        for section in &empty_sections {
            println!("  empty: ## {} — {}", section.heading, section.guidance);
        }
        if next.is_empty() {
            println!("  next: nothing — the brief is approved and clean");
        }
        for (i, step) in next.iter().enumerate() {
            println!("  next {}: {} — {}", i + 1, step.step, step.why);
        }
        println!("  `canon briefs check` lists the findings");
    }
    0
}
