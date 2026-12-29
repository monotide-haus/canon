//! The checks of one approval before anything is written: the brief's blockers, the digest that was read and the policy pre-check.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::lint::Level;
use canon_gate::GateContext;
use canon_ingest::contract::Standing;
use canon_model::files::brief::BriefRead;
use canon_model::{ChangeId, ReferenceWaiver};

use crate::advisory::Tolerance;
use crate::brief_approve::policy::PolicyPlan;
use crate::brief_approve::{already_approved_so, approved_text, hint_for, refuse, Item, Opts};
use crate::brief_check::{check_to_read, Finding, Waiver};
use crate::cli_error::CliError;
use crate::delegation::ApprovalDelegation;

/// A brief that passed every check and waits to be written.
pub(crate) struct Checked {
    pub(crate) change: ChangeId,
    pub(crate) brief: String,
    pub(crate) path: std::path::PathBuf,
    pub(crate) text: String,
    /// The brief and the policy already carry this very approval.
    pub(crate) unchanged: bool,
    /// The code tree the approval records (0.37), when there is one.
    pub(crate) tree: Option<String>,
    /// The name the line carries: the human's, or the policy entry's `approver` of a delegated approval.
    pub(crate) by: String,
    /// The words the line carries: the human's, canon's of an approval that rests on a plan review, or the delegated approver's own.
    pub(crate) note: String,
    /// The delegation of a delegated approval (0.46).
    pub(crate) delegation: Option<ApprovalDelegation>,
    /// The risks the entry of a delegated approval keeps for a person (0.62.2).
    pub(crate) untouched: Option<Vec<canon_model::files::brief::Touch>>,
    /// What a plan review still holds against a brief approved on the approver's own reading, said as warnings (0.61.3).
    pub(crate) concerns: Vec<String>,
    /// The digest the approval binds: the brief's contract digest, or the one the standing approval already holds.
    pub(crate) digest: String,
    /// What the approval reads of the brief now (0.62).
    pub(crate) read: BriefRead,
    /// The design reference waivers in force; empty when no pin is on for the brief.
    pub(crate) waivers: Vec<ReferenceWaiver>,
    /// The ref the call gave (`--relay-ref`).
    pub(crate) want_ref: Option<String>,
    /// Constructed format-2 `QuotedFrom` when relayed (0.58a F2).
    pub(crate) quoted_from: Option<canon_model::QuotedFrom>,
    /// Unpaired format-2 entry's `approved_at` reused during entry-first crash recovery (0.58a F2).
    pub(crate) reuse_approved_at: Option<String>,
    /// The lines of `Decisions this replaces` that name no record or no answer: the approver is shown them.
    pub(crate) unrecorded: Vec<String>,
    /// The code names the approval passes over because a standing approving review read them (0.62.3), said as a warning.
    pub(crate) passed: Option<String>,
    /// The findings at `warn` the brief is approved with (0.73), said as one warning.
    pub(crate) warned: Vec<Finding>,
    /// True when the `change_state` approved head already matches this brief and only the
    /// `Approved:` display line (and/or policy co-approval) needs repair without appending a
    /// duplicate `change_state` record (0.58b F4).
    pub(crate) repair_line_only: bool,
    /// The `Approved:` line (and the policy approval with it) is written.
    pub(crate) write_line: bool,
}

/// What a person's own approval of `change` is warned of: the records that do not read, over which a delegated one is refused.
fn unread_concerns(repo: &Path, change: &ChangeId) -> Vec<String> {
    match crate::round_cap::unread_records(repo, &[change.as_str()]) {
        Ok(records) => records
            .into_iter()
            .map(|(path, detail)| {
                format!("`{path}` does not read, so what it holds was not weighed: {detail}")
            })
            .collect(),
        Err(unread) => vec![unread.message().to_string()],
    }
}

/// The checks of one approval, none of which writes: the answer is one line,
/// the brief exists and reads, `canon briefs check` has no blocker, the page's
/// copy (when there is one) is the file, and an `Approved:` line can be
/// appended where it will be read.
pub(crate) fn check_one(
    repo: &Path,
    item: Item<'_>,
    by: &str,
    note: &str,
    policy: &PolicyPlan,
    opts: Opts<'_>,
    tree: Option<&str>,
) -> Result<Checked, CliError> {
    // The one read of the brief: what is checked, what `--digest` names and what the approval binds are one text.
    let mut tolerance = Tolerance::levels_only(repo);
    let (checked, text) = check_to_read(repo, item.change, &mut tolerance)?;
    // A deferred or dropped change takes no approval (0.42 `canon changes defer|drop`): refused with nothing written.
    let states = crate::change_state::local_states(repo);
    if let Some(error) = crate::change_state::closed_refusal(&states, &checked.change) {
        return Err(error);
    }
    let path = repo.join(&checked.brief);
    let (bound, read) = crate::brief_bind::bind(repo, &text)?;
    if let Some(shown) = opts.shown {
        verify_shown(
            repo,
            &checked.change,
            &checked.brief,
            &path,
            &bound,
            shown,
            match (opts.delegated, opts.relay) {
                (Some(_), _) => Reader::Delegate,
                (None, Some(_)) => Reader::Relayed,
                (None, None) => Reader::Person,
            },
        )?;
    }
    if let Some(expected) = item.expected_sha256 {
        verify_page(&checked.brief, &bound, expected)?;
    }
    // Said once per configured path, whatever the number of briefs of the call.
    for found in &checked.evaluation.findings {
        if found.rule == crate::brief_refs::DESIGN_PATH_RULE {
            crate::json_out::warn("BRIEF_DESIGN_PATH_UNMATCHED", found.hint.clone());
        }
    }
    // Coverage rules (a flow step with no scenario or no failure case) gate
    // shipping, not approval: the human approves the scope before its
    // scenarios exist, and re-approves a changed scope mid-build (0.19 D3).
    let (blockers, passed) = split_blockers(
        repo,
        &checked.change,
        &checked.evaluation.findings,
        &text,
        checked.ledger.as_ref(),
    );
    if !blockers.is_empty() {
        return Err(refuse(
            "BRIEF_INVALID",
            &format!("{} has {} blocker finding(s): {}; `canon briefs check` shows them, and the human approves a brief only once they are cleared", checked.brief, blockers.len(), lines_of(&blockers)),
        )
        .reason("BLOCKERS").hint(atip::Hint::text(format!("run `canon briefs check`, clear the blockers it lists{}, then ask the human to approve", crate::served::in_brief(checked.change.as_str())))));
    }
    let passed = (!passed.is_empty()).then(|| lines_of(&passed));
    let warned: Vec<Finding> = checked
        .evaluation
        .findings
        .iter()
        .filter(|f| f.level == Level::Warn && !f.fixed)
        .cloned()
        .collect();
    let unrecorded = crate::brief_parts::unrecorded(&text, &checked.language);
    let excerpts: Vec<(usize, String)> = unrecorded
        .iter()
        .map(|entry| (entry.line, crate::brief_check::excerpt(&entry.text)))
        .collect();
    crate::brief_parts::warn_unrecorded(
        &checked.brief,
        excerpts.iter().map(|(line, text)| (*line, text.as_str())),
    );
    // A delegated approval cannot tell an approval file that does not read from a policy nobody approved, so it is refused by
    // that cause before its conditions are judged (0.61.6, #353).
    if let (Some(_), Some(refusal)) = (opts.delegated, &policy.unreadable) {
        return Err(refusal.clone());
    }
    // Under a delegation (0.46) the name, the words and the marker are read per id from the entry and what the approval rests on; the
    // conditions are checked here, after the refusals every approval makes, so an unmet one writes nothing.
    let granted = match opts.delegated {
        Some(call) => Some(crate::delegation::evaluate(
            &call.ctx,
            &call.standing,
            &checked.change,
            &crate::delegation::BriefFacts::read(&call.ctx, &checked.change, &text)?,
            call.role,
            crate::delegation::Who {
                actor: &call.actor,
                session: &call.session,
            },
            call.note.as_deref(),
            // `verify_shown` compared the digest above: the one given is of this text.
            opts.shown
                .is_some_and(|shown| shown.contains_key(checked.change.as_str())),
        )?),
        None => None,
    };
    let (by, note) = match &granted {
        Some(granted) => (granted.approver.as_str(), granted.note.as_str()),
        None => (by, note),
    };
    let delegation = granted.as_ref().map(|granted| &granted.delegation);
    let want_ref = opts.relay_ref.map(|r| r.trim().to_string());
    let want_quote = opts.relay.and_then(|r| {
        want_ref.as_ref().map(|src| canon_model::QuotedFrom {
            source: src.clone(),
            via: r.tool.clone(),
            exact: note.to_string(),
            prefix: None,
            suffix: None,
        })
    });

    // 0.58b F4: authority for brief approval is the unique head `change_state` record (never `Approved:` line alone).
    let current_head = crate::change_state::current_state_checked(&states, &checked.change)
        .map_err(|violation| {
            crate::read_cause::repo_error(format!(
                "change `{}` has a forked change_state chain: {}",
                checked.change.as_str(),
                violation.detail
            ))
            .hint(atip::Hint::text(crate::served::or(
                "inspect `.canon/ledger/kind=change_state/` and resolve the fork before approving",
                "the server keeps those records: whoever runs the server resolves the fork",
            )))
        })?;
    let head_approved =
        current_head.filter(|head| head.state == canon_model::ChangeDecision::Approved);
    // The head approval covers the brief when its contract stands and it read the `touches` and the `workflow` the brief
    // lists now; a changed list or tag takes a new approval.
    let judge =
        crate::brief_bind::Judge::with_required(repo, &checked.change, read.required.clone());
    let standing_digest = head_approved.as_ref().and_then(|head| {
        let recorded = head.brief_digest.as_deref()?;
        match judge.standing(recorded, head.brief_read.as_ref(), &text) {
            Standing::Stands { touches }
                if touches == read.touches
                    && judge.workflow_read(recorded, head.brief_read.as_ref(), &text)
                        == Some(read.workflow.clone()) =>
            {
                Some(recorded)
            }
            _ => None,
        }
    });
    let read_pins = checked.evaluation.pins;
    let waivers = if read_pins.is_some() {
        reference_waivers(&checked.evaluation.waivers)
    } else {
        Vec::new()
    };
    // With a pin on, the head approval also has to have read these pins and recorded these waivers.
    let head_same = head_approved.as_ref().is_some_and(|head| {
        standing_digest.is_some()
            && head.approver == by
            && head.words.as_deref().unwrap_or(&head.reason) == note
            && head.code_tree.as_deref() == tree
            && head.relay.as_ref() == opts.relay
            && same_delegation(
                crate::brief::delegation_from_record(head, None).as_ref(),
                delegation,
            )
            && read_pins.as_ref().is_none_or(|now| {
                head.brief_read
                    .as_ref()
                    .and_then(|read| read.pins.as_ref())
                    .map_or(now.is_empty(), |then| then == now)
                    && head.reference_waivers == waivers
            })
    });
    // A new approval of an approved brief, where a failing citation is no blocker, is refused over one as a first
    // approval is.
    if !head_same && checked.evaluation.approved && read_pins.is_some() {
        let failing = crate::brief_check::failing_pins(repo, &path, &text, tolerance.levels()?)?;
        if !failing.is_empty() {
            let listed = failing
                .iter()
                .map(|f| format!("{} line {}: {}", f.rule, f.line, f.hint))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(refuse(
                "BRIEF_INVALID",
                &format!("{} has {} pinned citation(s) that fail, and no new approval is recorded over one: {listed}", checked.brief, failing.len()),
            )
            .reason("BLOCKERS")
            .hint(atip::Hint::text("fix or waive the citations the message names, then ask the human to approve")));
        }
    }
    if head_same {
        if let (Some(head), Some(q)) = (head_approved.as_ref(), want_quote.as_ref()) {
            if let Some(existing_q) = head.quoted_from.as_ref() {
                let same_provenance = head.on_behalf_of.as_deref() == Some(by)
                    && existing_q.source == q.source
                    && existing_q.via == q.via
                    && existing_q.exact == q.exact;
                if !same_provenance {
                    return Err(crate::cli_error::refused(
                        "INPUT_INVALID",
                        format!(
                            "{} already carries a relayed approval whose provenance (`{}`) differs from the supplied `--relay-ref` (`{}`)",
                            checked.brief, existing_q.source, q.source
                        ),
                    )
                    .reason("APPROVAL_PROVENANCE_CONFLICT")
                    .field("/relayRef")
                    .hint(atip::Hint::text(
                        format!("do not overwrite existing approval provenance; reopen or edit the brief{} before recording a new human decision", crate::served::in_brief(checked.change.as_str())),
                    )));
                }
            }
        }
    }
    // A repair of the display line keeps the digest the record holds.
    let digest = match standing_digest {
        Some(recorded) if head_same => recorded.to_string(),
        _ => bound,
    };
    let line_same =
        head_same && already_approved_so(&text, &digest, by, note, opts.relay, delegation, tree);
    // An approval file that does not read is never replaced by a brief approval: every direct or relayed id refuses, a repeat included.
    if let Some(refusal) = &policy.unreadable {
        return Err(refusal.clone());
    }

    let unchanged = head_same && line_same && !policy.co_approve;
    let repair_line_only = head_same && !unchanged;
    let write_line = !unchanged;

    if write_line {
        approved_text(
            &text,
            by,
            "1970-01-01T00:00:00Z",
            note,
            opts.relay,
            delegation,
            tree,
            &digest,
            &read.required,
        )
        .map_err(|e| {
            refuse("BRIEF_INVALID", &format!("{}: {e}", checked.brief)).reason("UNAPPROVABLE")
        })?;
    }
    let approval_file = repo.join(canon_model::paths::POLICY_APPROVAL_FILE);
    let mut targets: Vec<&Path> = Vec::new();
    if write_line {
        // A kept approval is no target: a read-only approval file of the current digest does not refuse the brief's approval.
        if policy.co_approve {
            crate::policy_approval::require_valid_policy(repo)?;
            targets.push(approval_file.as_path());
        }
        targets.push(path.as_path());
    }
    for target in targets {
        crate::write_mode::check_writable(target)
            .map_err(|e| crate::write_mode::unwritable(target, &e))?;
    }
    let (by, note, delegation) = (by.to_string(), note.to_string(), delegation.cloned());
    let (concerns, untouched) = granted.map_or_else(
        || (unread_concerns(repo, &checked.change), None),
        |granted| (granted.concerns, Some(granted.untouched)),
    );
    // The approval's `change_state` record is a target too; a repair of the line alone writes none.
    if write_line && !repair_line_only {
        crate::write_mode::check_kinds_writable(
            &repo.join("canon.yaml"),
            &[canon_model::RecordKind::ChangeState],
        )?;
    }
    if !unchanged {
        tolerance.say("canon briefs approve");
    }
    Ok(Checked {
        change: checked.change,
        brief: checked.brief,
        path,
        text,
        unchanged,
        tree: tree.map(str::to_string),
        by,
        note,
        delegation,
        untouched,
        concerns,
        digest,
        waivers,
        read: BriefRead {
            pins: read_pins,
            ..read
        },
        want_ref,
        quoted_from: want_quote,
        reuse_approved_at: None,
        repair_line_only,
        unrecorded: unrecorded.into_iter().map(|entry| entry.text).collect(),
        passed,
        warned,
        write_line,
    })
}

/// The waive entries that can clear a design reference finding: the ones an approval with a pin on lists.
fn reference_waivers(waivers: &[Waiver]) -> Vec<ReferenceWaiver> {
    waivers
        .iter()
        .filter(|w| {
            ["brief.design-ref", "brief.conditional-ref"].contains(&w.rule.as_str())
                && w.section == "brief"
        })
        .map(|w| ReferenceWaiver {
            rule: w.rule.clone(),
            reason: w.reason.clone(),
            match_text: w.match_text.clone(),
        })
        .collect()
}

/// Whether the approval on record and the one now asked for rest on the same thing: neither on a delegation, both on the same plan
/// review, or both on the same actor's own reading.
fn same_delegation(
    recorded: Option<&ApprovalDelegation>,
    now: Option<&ApprovalDelegation>,
) -> bool {
    match (recorded, now) {
        (None, None) => true,
        (Some(recorded), Some(now)) => {
            recorded.review_id == now.review_id
                && (now.review_id.is_some() || recorded.actor == now.actor)
        }
        _ => false,
    }
}

/// Whose reading a shown digest is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    /// The person who approves in their own name (their shell, or a page that shows them the brief).
    Person,
    /// The person whose answer an agent relays.
    Relayed,
    /// The agent that approves under the policy's delegation.
    Delegate,
}

/// `Err` unless the digest that was read for `change` (`shown`) is the
/// contract digest `now` of the brief: an approval is of what was read.
fn verify_shown(
    repo: &Path,
    change: &ChangeId,
    brief: &str,
    path: &Path,
    now: &str,
    shown: &BTreeMap<String, String>,
    reader: Reader,
) -> Result<(), CliError> {
    let delegated = reader == Reader::Delegate;
    // A relayed approval that names no digest takes the text `briefs get --body` showed (0.62.3).
    let noted = match shown.get(change.as_str()) {
        None if reader == Reader::Relayed => crate::shown::relayed_brief(repo, change.as_str()),
        _ => None,
    };
    let Some(digest) = shown.get(change.as_str()).or(noted.as_ref()) else {
        let message = match reader {
            Reader::Delegate => DELEGATED_NEEDS_DIGEST,
            Reader::Relayed => RELAYED_NEEDS_DIGEST,
            Reader::Person => DIRECT_NEEDS_DIGEST,
        };
        return Err(crate::cli_error::refused("INPUT_INVALID", message)
            .reason("VALIDATOR")
            .field("/digest")
            .hint(atip::Hint::text(stale_hint(delegated))));
    };
    if crate::shown::named(repo, change.as_str(), path, digest, now)?.eq_ignore_ascii_case(now) {
        return Ok(());
    }
    if reader == Reader::Person {
        return Err(crate::cli_error::refused(
            crate::dashboard_briefs::CHANGED_SINCE_PAGE_LOAD,
            format!("{brief} is {now} now, but the approval names {digest}, the text that was read; nothing was recorded"),
        )
        .field("/digest")
        .hint(atip::Hint::text("read the brief as it is now (reload the page), then approve it again")));
    }
    let message = if delegated {
        format!("{brief} is {now} now, but the approver read {digest}; a delegated approval binds to the brief as it was read, so nothing was recorded")
    } else {
        format!("{brief} is {now} now, but the human was shown {digest}; the human must answer for the brief as it is, so nothing was recorded")
    };
    Err(crate::cli_error::refused("RELAY_DIGEST_STALE", message)
        .field("/digest")
        .hint(atip::Hint::text(stale_hint(delegated))))
}

pub(crate) const RELAYED_NEEDS_DIGEST: &str = "a relayed approval needs, for each change it approves, the text the human was shown, and canon noted none for this session: show it with `canon briefs get <change> --body` in this session, or pass --digest <change>=<the digest it printed>";
pub(crate) const DIRECT_NEEDS_DIGEST: &str = "an approval that gives --digest needs, for each change it approves, the digest of the text read: pass --digest <change>=<the digest `canon briefs get <change> --body` printed> for every change, or none";
pub(crate) const DELEGATED_NEEDS_DIGEST: &str = "a delegated approval that gives --digest needs, for each change it approves, the digest the approver read: pass --digest <change>=<the digest `canon briefs get <change> --body` printed> for every change, or none";

/// What recovers from a `--digest` that does not match: the human is asked again for a relayed approval; a delegated approver just reads the brief again.
pub(crate) fn stale_hint(delegated: bool) -> Cow<'static, str> {
    if delegated {
        "run `canon briefs get <change> --body` again, read the brief as it is, and run the delegated approval again with the digest it prints; no human is asked again".into()
    } else {
        hint_for("RELAY_DIGEST_STALE")
    }
}

/// The findings that stop an approval: those at `error`, coverage rules and `brief.unattributed` excluded
/// (human approval requires no author record, and `--delegated` checks attribution in `delegation::evaluate`).
pub fn approval_blockers(findings: &[Finding]) -> Vec<&Finding> {
    findings
        .iter()
        .filter(|f| {
            f.level.blocks()
                && !crate::brief_check::COVERAGE_RULES.contains(&f.rule.as_ref())
                && f.rule != crate::brief_check::UNATTRIBUTED_RULE
        })
        .collect()
}

/// [`approval_blockers`] of the brief `text` of `change`, without what a standing approving review lets by (0.62.3): a code
/// name on a line that review read, and a waiver of its rule. Those come second. The ledger is read only when the brief
/// names code, and `ledger` is used when the caller holds it.
pub(crate) fn split_blockers<'a>(
    repo: &Path,
    change: &ChangeId,
    findings: &'a [Finding],
    text: &str,
    ledger: Option<&GateContext>,
) -> (Vec<&'a Finding>, Vec<&'a Finding>) {
    let blockers = approval_blockers(findings);
    if !blockers.iter().any(|f| crate::brief_check::names_code(f)) {
        return (blockers, Vec::new());
    }
    let loaded;
    let ctx = if let Some(ctx) = ledger {
        ctx
    } else {
        let Ok(ctx) = crate::delegation::load_context(repo) else {
            return (blockers, Vec::new());
        };
        loaded = ctx;
        &loaded
    };
    let Some(layout) = crate::delegation::reviewed(ctx, change, text) else {
        return (blockers, Vec::new());
    };
    let read = |line: usize| {
        layout
            .parts
            .iter()
            .any(|part| part.bound && part.lines.contains(&(line - 1)))
    };
    blockers.into_iter().partition(|f| {
        // a waiver is in the frontmatter, which no review binds, and it clears nothing
        !crate::brief_check::names_code(f) || (f.rule != "brief.waiver-invalid" && !read(f.line))
    })
}

/// The rule and line of each finding, as a refusal and a warning name them.
fn lines_of(findings: &[&Finding]) -> String {
    findings
        .iter()
        .map(|f| format!("{} line {}", f.rule, f.line))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `Err` unless `digest`, the contract digest of the brief as read now, is the one whose hex the page holds
/// (`expected`): an edit outside the contract is no change of what the page showed.
fn verify_page(brief: &str, digest: &str, expected: &str) -> Result<(), CliError> {
    if digest
        .strip_prefix("sha256:")
        .is_some_and(|hex| hex.eq_ignore_ascii_case(expected))
    {
        return Ok(());
    }
    Err(crate::dashboard_briefs::changed_since_page_load(brief))
}
