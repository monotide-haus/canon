//! `canon works close`: the result of each deliverable, and where each row of the list stands.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path};

use canon_model::work_event::{
    AsOf, AttributionMethod, Deliverable, ResultPlace, RowOutcome, RowState, VarianceReason,
    WaitSplitStatus, WorkClosing, WorkOpening, WorkResult, WorkRow, WorkSettlement, WorkState,
};
use canon_model::{ChangeId, EvidenceRecord, RecordKind, WorkContent, WorkEventId, WorkId, paths};
use canon_store::code_commit;
use canon_store::git_tier::GitTier;
use canon_store::tier::{Tier, TierQuery};
use chrono::Utc;

use super::act::{self, Call};
use super::arguments::at;
use super::claim::some;
use super::close_workflow::check_workflow_started;
use super::compare::is_repository;
use super::find::{self, Found};

/// A `--change` reference for `canon works close`: either a local `<slug>` or a cross-repo
/// `<owner>/<repo>:<slug>` (0.83).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkChangeRef {
    pub repo: Option<String>,
    pub change: ChangeId,
}

impl WorkChangeRef {
    pub fn display(&self) -> String {
        match &self.repo {
            Some(repo) => format!("{repo}:{}", self.change.as_str()),
            None => self.change.as_str().to_string(),
        }
    }
}

/// Parses `--change <slug>` or `--change <owner>/<repo>:<slug>` for `canon works close`.
pub fn parse_change_ref(raw: &str) -> Result<WorkChangeRef, String> {
    let trimmed = raw.trim();
    if let Some((repo, slug)) = trimmed.split_once(':') {
        if !is_repository(repo) {
            return Err(format!(
                "`{trimmed}` is not a valid `<owner>/<repo>:<change-id>` reference"
            ));
        }
        let change = ChangeId::parse(slug)
            .map_err(|err| format!("`{slug}` is not a valid change id: {err}"))?;
        Ok(WorkChangeRef {
            repo: Some(repo.to_string()),
            change,
        })
    } else {
        let change = ChangeId::parse(trimmed)
            .map_err(|err| format!("`{trimmed}` is not a valid change id: {err}"))?;
        Ok(WorkChangeRef { repo: None, change })
    }
}
use super::list::{is_work_ready, standing_blocked_targets_excluding};
use super::open::pairs;
use super::place::Place;
use super::report::WorkCloseReport;
use super::{described, lines, merged, open_state, own, view};
use crate::cli::works::WorkCloseArgs;
use crate::cli_error::{CliError, failed, refused};
use crate::context::resolve_repo_root;

fn invalid(field: &str, why: String, hint: &str) -> CliError {
    at(refused("WORK_RESULT_INVALID", why), field).hint(atip::Hint::text(hint))
}

/// Whether `path` is a file of the code or of the records, inside the repository.
pub(crate) fn is_file(repo: &Path, path: &str) -> bool {
    let inside = Path::new(path)
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if !inside {
        return false;
    }
    // on a server the disk holds the records and what came with the call; the code is in the commit
    let on_disk = code_commit::named().is_none() || path.starts_with(".canon/");
    (on_disk && repo.join(path).is_file())
        || matches!(code_commit::committed(repo, path), Ok(Some(_)))
}

/// Whether `value` is an address, or `<owner>/<name>#<number>`.
pub(crate) fn is_elsewhere(value: &str) -> bool {
    let is_numbered = value.split_once('#').is_some_and(|(repository, number)| {
        is_repository(repository)
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
    });
    let is_word = !value.contains(|c: char| c.is_whitespace() || c.is_control());
    is_word && (is_numbered || value.contains("://"))
}

/// Whether `value` is `<owner>/<name>@<7..=40 hex>`.
pub(crate) fn is_qualified_commit(value: &str) -> bool {
    value.split_once('@').is_some_and(|(repository, sha)| {
        is_repository(repository)
            && (7..=40).contains(&sha.len())
            && sha.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// Whether `reference` matches an existing evidence record in `repo`'s ledger, staging, or archive.
pub(crate) fn evidence_exists(repo: &Path, reference: &str) -> bool {
    if reference.is_empty() || reference.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return false;
    }
    if (reference.starts_with(".canon/ledger/kind=evidence/")
        || reference.starts_with(".canon/archive/kind=evidence/"))
        && is_file(repo, reference)
    {
        return true;
    }
    let matches_record = |raw: &canon_model::RawRecord| -> bool {
        if let Ok(resolved) = canon_store::partition::resolve_name(RecordKind::Evidence, &raw.0) {
            let stem = resolved.stem();
            if stem == reference || format!("{stem}.json") == reference {
                return true;
            }
        }
        let Ok(record) = serde_json::from_value::<EvidenceRecord>(raw.0.clone()) else {
            return false;
        };
        if let Some(digest) = record.envelope.digest.as_deref() {
            if digest == reference {
                return true;
            }
            let hex = digest.strip_prefix("sha256:").unwrap_or(digest);
            let needle = reference.strip_prefix("sha256:").unwrap_or(reference);
            if hex == needle || (needle.len() >= 12 && hex.starts_with(needle)) {
                return true;
            }
        }
        if let Some(sha) = record.evidence_sha.as_ref().map(canon_model::Sha::as_str) {
            let needle = reference.strip_prefix("sha256:").unwrap_or(reference);
            if sha == needle || (needle.len() >= 12 && sha.starts_with(needle)) {
                return true;
            }
        }
        record
            .run_id
            .as_ref()
            .is_some_and(|id| id.to_string() == reference)
            || record
                .scenario_id
                .as_ref()
                .is_some_and(|id| id.as_str() == reference)
            || record
                .task_id
                .as_ref()
                .is_some_and(|id| id.as_str() == reference)
    };
    let ledger_root = repo.join(paths::LEDGER_DIR);
    let mut dirs = Vec::new();
    if ledger_root.is_dir() {
        dirs.push(ledger_root.clone());
    }
    let staging = crate::gate::evidence_staging_dir(&ledger_root);
    if staging.is_dir() {
        dirs.push(staging);
    }
    for dir in dirs {
        let tier = GitTier::new(dir);
        if let Ok(read) = tier.read(&TierQuery::kind(RecordKind::Evidence))
            && read.records.iter().any(matches_record)
        {
            return true;
        }
        if let Ok(history) = tier.read_history(RecordKind::Evidence)
            && history.records.iter().any(matches_record)
        {
            return true;
        }
    }
    false
}

/// Whether `reference` is a structured decision reference (not a generic placeholder word).
fn is_valid_decision_ref(repo: &Path, reference: &str) -> bool {
    if reference.is_empty() || reference.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = reference.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "none"
            | "done"
            | "ok"
            | "yes"
            | "no"
            | "n/a"
            | "na"
            | "wip"
            | "tbd"
            | "todo"
            | "fixed"
            | "completed"
            | "unknown"
            | "placeholder"
            | "null"
            | "true"
            | "false"
    ) {
        return false;
    }
    if is_elsewhere(reference) || is_file(repo, reference) {
        return true;
    }
    if let Some(num) = reference.strip_prefix('#') {
        return !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit());
    }
    if reference.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    let allowed =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'#' | b'/');
    let has_separator = reference
        .bytes()
        .any(|b| matches!(b, b'-' | b'_' | b':' | b'#' | b'/'));
    let has_digit = reference.bytes().any(|b| b.is_ascii_digit());
    reference
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic())
        && reference.bytes().all(allowed)
        && has_separator
        && has_digit
}

use super::decision_verifier::{ConfiguredDecisionVerifier, verify_decision_ref_with};

/// Where a result is, as `--delivered` says it.
fn place_of(place: &Place, row: Deliverable, value: &str) -> Result<ResultPlace, CliError> {
    let repo = &place.repo;
    if let Some(reference) = value.strip_prefix("evidence:").map(str::trim) {
        if evidence_exists(repo, reference) {
            return Ok(ResultPlace::Evidence(reference.to_string()));
        }
        return Err(invalid(
            "/delivered",
            format!(
                "the result of `{}`, `{value}`, names no recorded evidence in this repository",
                row.as_str()
            ),
            "record evidence first (`canon evidence add`), then pass its digest, run id, scenario id, or task id as `evidence:<id>`",
        ));
    }
    if let Some(reference) = value.strip_prefix("decision:").map(str::trim) {
        if is_valid_decision_ref(repo, reference) {
            if let Some(source) = place.decision_verifier.as_ref() {
                let verifier = ConfiguredDecisionVerifier { source, repo };
                verify_decision_ref_with(&verifier, row, reference)?;
            }
            return Ok(ResultPlace::Decision(reference.to_string()));
        }
        return Err(invalid(
            "/delivered",
            format!(
                "the result of `{}`, `{value}`, is not a structured decision reference",
                row.as_str()
            ),
            "name a structured decision id (such as `decision:ADR-42`, `decision:#12`, `decision:org/repo#7`), a URL, or a file path in the repository",
        ));
    }
    let is_id = (7..=64).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit());
    if place.is_without_code() {
        if is_elsewhere(value) || is_qualified_commit(value) {
            return Ok(ResultPlace::Reference(value.to_string()));
        }
        return Err(invalid(
            "/delivered",
            format!(
                "the result of `{}`, `{value}`, is no verifiable reference outside {}, which has no code",
                row.as_str(),
                place.here
            ),
            "name `<owner/name>@<commit>`, `<owner/name>#<number>`, a URL, a recorded `evidence:<id>`, or a structured `decision:<reference>`",
        ));
    }
    if is_id && let Ok(commit) = crate::git_rev::resolve_rev(repo, value) {
        return Ok(ResultPlace::Commit(commit));
    }
    if is_file(repo, value) {
        return Ok(ResultPlace::File(value.to_string()));
    }
    Err(invalid(
        "/delivered",
        format!(
            "the result of `{}`, `{value}`, is no commit and no file of this repository",
            row.as_str()
        ),
        "name a commit that is pushed, a file by its path in the repository, a recorded `evidence:<id>`, or a structured `decision:<reference>`",
    ))
}

/// The results of the call, in the order of the deliverables.
fn results(
    place: &Place,
    found: &Found,
    opening: &WorkOpening,
    args: &WorkCloseArgs,
) -> Result<Vec<WorkResult>, CliError> {
    let mut given: BTreeMap<Deliverable, Vec<ResultPlace>> = BTreeMap::new();
    for (row, value) in pairs(&args.delivered) {
        given
            .entry(row)
            .or_default()
            .push(place_of(place, row, value)?);
    }
    for (row, value) in pairs(&args.passed) {
        if given.contains_key(&row) {
            return Err(invalid(
                "/passed",
                format!("`{}` has a result and is passed on too", row.as_str()),
                "say one of the two for each row",
            ));
        }
        let to = find::anywhere(place, value)?
            .filter(|to| to.id != found.id)
            .ok_or_else(|| {
                invalid(
                    "/passed",
                    format!(
                        "`{value}` is no other work, so nobody delivers `{}`",
                        row.as_str()
                    ),
                    "`canon works list` shows the works; open the one that delivers it first",
                )
            })?;
        if to.state() != WorkState::Open {
            return Err(invalid(
                "/passed",
                format!(
                    "the work {} is {}, so nobody delivers `{}` there any more",
                    to.id,
                    to.state().as_str(),
                    row.as_str()
                ),
                "name an open work; when the other one delivered the row already, give its result with `--delivered`",
            ));
        }
        let to = WorkId::parse(&to.id).map_err(|error| failed("INTERNAL", error.to_string()))?;
        given
            .entry(row)
            .or_default()
            .push(ResultPlace::PassedTo(to));
    }
    let needed: Vec<Deliverable> = opening
        .deliverables
        .iter()
        .filter(|held| held.performer.is_some())
        .map(|held| held.row)
        .collect();
    if let Some(row) = given.keys().find(|row| !needed.contains(row)) {
        let passed = pairs(&args.passed).iter().any(|(given, _)| given == row);
        return Err(invalid(
            if passed { "/passed" } else { "/delivered" },
            format!("the work does not deliver `{}`", row.as_str()),
            "`canon works get` shows what it delivers",
        ));
    }
    let missing: Vec<&str> = needed
        .iter()
        .filter(|row| !given.contains_key(row))
        .map(|row| row.as_str())
        .collect();
    if let Some(first) = missing.first() {
        let opened = found.work.events.first().map(|event| event.envelope.at);
        let merged = opening.branches.iter().find_map(|branch| {
            let commit = merged::merged_as(&place.repo, branch, opened?)?;
            Some(format!(
                "the branch {branch} was merged as {commit}: `--delivered {first}={commit}`"
            ))
        });
        return Err(at(refused(
            "WORK_RESULT_REQUIRED",
            format!("nothing says what came of `{}`", missing.join("`, `")),
        ), "/delivered")
        .expected(missing.iter().map(ToString::to_string).collect::<Vec<_>>())
        .hint(atip::Hint::text(merged.unwrap_or_else(|| {
            format!(
                "add `--delivered {first}=<commit or file>`, or `--passed {first}=<work>` when another work delivers it"
            )
        }))));
    }
    Ok(given
        .into_iter()
        .flat_map(|(row, places)| places.into_iter().map(move |is| WorkResult { row, is }))
        .collect())
}

/// Refuses a list in which a row has no state, or is done/not_applicable/deferred/dropped without required fields.
fn require_states(list: &[WorkRow], states: &[RowOutcome]) -> Result<(), CliError> {
    let known: HashMap<&str, &RowOutcome> =
        states.iter().map(|row| (row.id.as_str(), row)).collect();
    let mut without_state = Vec::new();
    let mut without_proof = Vec::new();
    let mut without_ground = Vec::new();
    let mut without_defer_details = Vec::new();
    let mut without_drop_reason = Vec::new();
    for row in list {
        match known.get(row.id.as_str()) {
            None => without_state.push(row.id.clone()),
            Some(state) => match state.state {
                RowState::Done if state.proof.is_none() => without_proof.push(row.id.clone()),
                RowState::NotApplicable if state.proof.is_none() => {
                    without_ground.push(row.id.clone());
                }
                RowState::Deferred if state.to.is_none() || state.reason.is_none() => {
                    without_defer_details.push(row.id.clone());
                }
                RowState::Dropped if state.reason.is_none() => {
                    without_drop_reason.push(row.id.clone());
                }
                _ => {}
            },
        }
    }
    let mut problems = Vec::new();
    if !without_state.is_empty() {
        problems.push(format!("without a state: {}", some(&without_state)));
    }
    if !without_proof.is_empty() {
        problems.push(format!("done without a proof: {}", some(&without_proof)));
    }
    if !without_ground.is_empty() {
        problems.push(format!(
            "not applicable without a ground: {}",
            some(&without_ground)
        ));
    }
    if !without_defer_details.is_empty() {
        problems.push(format!(
            "deferred without target and reason: {}",
            some(&without_defer_details)
        ));
    }
    if !without_drop_reason.is_empty() {
        problems.push(format!(
            "dropped without a reason: {}",
            some(&without_drop_reason)
        ));
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(at(refused("WORK_ROWS_REQUIRED", problems.join("; ")), "/rows")
        .hint(atip::Hint::text(
            "write `<row><TAB><state><TAB><proof>` for every row into a file (`done`, `open`, `not_applicable`, `deferred`, or `dropped`), and add `--rows <file>`; `done` needs a proof, `not_applicable` a ground, `deferred` a target and reason, and `dropped` a reason",
        )))
}

/// Standing `block` events of `found`: `(event_id, blocked_work_ref)`.
fn standing_blocks(found: &Found) -> Vec<(WorkEventId, String)> {
    found
        .work
        .events
        .iter()
        .filter_map(|event| match &event.content {
            WorkContent::Block(stop) => {
                let already_settled = found.work.events.iter().any(|later| {
                    matches!(&later.content, WorkContent::Settle(end) if end.of == event.event_id)
                });
                (!already_settled).then(|| (event.event_id, stop.what.clone()))
            }
            _ => None,
        })
        .collect()
}

fn close(args: &WorkCloseArgs) -> Result<(WorkCloseReport, bool), CliError> {
    let repo = resolve_repo_root(&args.repo);
    let given = args
        .rows
        .as_deref()
        .map(|file| lines::states(&repo, file).map(|states| (file, states)))
        .transpose()?;
    let wait_split_status = args.wait_split_status.map(WaitSplitStatus::from);
    let attribution_method = args.attribution_method.map(AttributionMethod::from);
    let variance_reason = args.variance_reason.map(VarianceReason::from);
    let mut asked = serde_json::json!({
        "call": "works close", "work": args.work, "delivered": args.delivered, "passed": args.passed,
        "rows": given.as_ref().map(|(_, states)| states), "rev": args.rev, "current": args.current, "number": args.number,
        "whatChanged": args.what_changed, "verifiedAt": args.verified_at,
        "observationSurface": args.observation_surface.map(|s| canon_model::work_event::ObservationSurface::from(s).as_str()),
        "basisRev": args.basis_rev, "verifyCommand": args.verify_command, "verifyExitCode": args.verify_exit_code,
        "verifyOutput": args.verify_output, "runVerify": args.run_verify,
        "nonConvergence": args.non_convergence, "attempts": args.attempts, "escalatedTo": args.escalated_to,
        "requested": args.requested, "unmet": args.unmet,
        "noChangeReason": args.no_change_reason, "closingReport": args.closing_report,
    });
    if let Some(v) = args.actual_active_min {
        asked["actualActiveMin"] = v.into();
    }
    if let Some(v) = args.actual_subagent_min {
        asked["actualSubagentMin"] = v.into();
    }
    if let Some(v) = args.actual_wait_min {
        asked["actualWaitMin"] = v.into();
    }
    if let Some(v) = args.machine_wait_min {
        asked["machineWaitMin"] = v.into();
    }
    if let Some(v) = args.blocked_wait_min {
        asked["blockedWaitMin"] = v.into();
    }
    if let Some(v) = wait_split_status {
        asked["waitSplitStatus"] = v.as_str().into();
    }
    if let Some(v) = args.tokens_in {
        asked["tokensIn"] = v.into();
    }
    if let Some(v) = args.tokens_total {
        asked["tokensTotal"] = v.into();
    }
    if let Some(v) = attribution_method {
        asked["attributionMethod"] = v.as_str().into();
    }
    if let Some(v) = variance_reason {
        asked["varianceReason"] = v.as_str().into();
    }
    if let Some(change) = &args.change {
        asked["change"] = change.display().into();
    }
    if let Some(receipt) = &args.receipt {
        asked["receipt"] = receipt.to_string_lossy().as_ref().into();
    }
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/work", args.work.as_deref()),
        asked,
    )?;
    let mut workflow_warning: Option<String> = None;
    let (events, new) = call.record(|call| {
        let Call { place, found, .. } = call;
        open_state::require_open(found)?;
        let held = own::require(place, found, &call.caller, args.number)?;
        described::require_described(found)?;
        let Some((_, opening)) = found.work.opening() else {
            return Err(refused(
                "WORK_RECORD_CONFLICT",
                format!(
                    "the opening of the work {} does not read, so nobody can say what it delivers",
                    found.id
                ),
            )
            .hint(atip::Hint::text(
                "`canon records missing` and the history of `.canon/ledger` show what became of its record",
            )));
        };
        if opening
            .for_repositories
            .as_deref()
            .is_some_and(|repos| repos.iter().any(|repo| repo.eq_ignore_ascii_case("none")))
        {
            return Err(at(
                refused(
                    "INPUT_INVALID",
                    format!(
                        "work {} lists literal `none` in `for_repositories`; replace it with a real repository or leave it empty",
                        found.id
                    ),
                ),
                "/forRepository",
            )
            .hint(atip::Hint::text(
                "use `<owner/name>` for repository-scoped works or omit literal `none` from `for_repositories`",
            )));
        }
        let results = results(place, found, opening, args)?;
        workflow_warning = check_workflow_started(place, found, opening, &results, args)?;
        let close_receipt = super::stage_receipt::validate_close_receipt(
            place,
            found,
            opening,
            args.receipt.as_deref(),
        )?;
        let rows = match given {
            Some((file, states)) => {
                lines::of_list(&opening.list, &states, file)?;
                states
            }
            None if opening.list.is_empty() => Vec::new(),
            None => view::states(
                &opening.list,
                view::last_draft(place, found)?.as_ref(),
                view::last_brief(found).as_ref(),
            ),
        };
        require_states(&opening.list, &rows)?;
        let as_of = if opening.list.is_empty() {
            None
        } else {
            let Ok(commit) = crate::git_rev::resolve_rev(&place.repo, &args.rev) else {
                return Err(invalid(
                    "/rev",
                    format!("`{}` names no commit the list could be true for", args.rev),
                    "name a commit of this repository with `--rev`",
                ));
            };
            Some(AsOf {
                commit,
                at: Utc::now(),
            })
        };
        let declared_scope: Option<Vec<String>> = args.change.as_ref().and_then(|cref| {
            let brief_repo = cref
                .repo
                .as_deref()
                .and_then(|r| place.repo_path(r))
                .unwrap_or(&place.repo);
            let brief_path = crate::brief::canon_brief(brief_repo, &cref.change)?;
            let text = canon_store::eio::read_to_string(&brief_path).ok()?;
            let paths = canon_ingest::brief::parse(&text)
                .frontmatter
                .map_or_default(|fm| fm.touched_paths);
            (!paths.is_empty()).then_some(paths)
        });
        let narrative = super::closing_report::build_closing_narrative(
            place,
            found,
            args,
            Some(call.caller.session.as_str()),
            declared_scope.as_deref(),
        )?;
        let closing = WorkClosing {
            results,
            rows,
            as_of,
            current: args.current,
            requested: narrative.requested,
            changed: narrative.changed,
            unmet: narrative.unmet,
            no_change_reason: narrative.no_change_reason,
            closing_rev: narrative.closing_rev,
            diff_hygiene: narrative.diff_hygiene,
            non_convergence: narrative.non_convergence,
            actual_active_min: args.actual_active_min,
            actual_subagent_min: args.actual_subagent_min,
            actual_wait_min: args.actual_wait_min,
            machine_wait_min: args.machine_wait_min,
            blocked_wait_min: args.blocked_wait_min,
            wait_split_status,
            tokens_in: args.tokens_in,
            tokens_total: args.tokens_total,
            attribution_method,
            variance_reason,
            workflow_unstarted: workflow_warning.as_ref().map(|_| true),
            close_receipt,
        };
        let mut contents = vec![WorkContent::Close(Box::new(closing))];
        // Atomically auto-settle every standing Block event held by this work in the same write vector.
        for (block_event_id, _) in standing_blocks(found) {
            contents.push(WorkContent::Settle(WorkSettlement {
                of: block_event_id,
                reference: None,
                note: Some("auto-settled on work close".to_string()),
            }));
        }
        Ok((Some(held.number), contents))
    })?;
    let found = &call.found;
    let closed = events.first().and_then(|event| match &event.content {
        WorkContent::Close(closing) => Some((event, closing.as_ref())),
        _ => None,
    });
    let Some((event, closing)) = closed else {
        return Err(failed("INTERNAL", "the call recorded no closing"));
    };
    if let Some(warning) = workflow_warning {
        crate::json_out::warn_at("WORKFLOW_REQUIRED", Some("/change"), warning);
    } else if closing.workflow_unstarted == Some(true) {
        crate::json_out::warn_at(
            "WORKFLOW_REQUIRED",
            Some("/change"),
            format!(
                "work {} closed without a started workflow (`workflow_unstarted: true`)",
                found.id
            ),
        );
    }
    let settled_ids: Vec<WorkEventId> = events
        .iter()
        .filter_map(|ev| match &ev.content {
            WorkContent::Settle(settlement) => Some(settlement.of),
            _ => None,
        })
        .collect();
    let mut newly_ready_works = Vec::new();
    if !settled_ids.is_empty() {
        let blocked_targets = standing_blocked_targets_excluding(
            &call.place,
            Some((found.repository.as_str(), found.id.as_str())),
        )?;
        let mut seen = Vec::new();
        for ev in &found.work.events {
            if !settled_ids.contains(&ev.event_id) {
                continue;
            }
            let WorkContent::Block(stop) = &ev.content else {
                continue;
            };
            if let Some(dependent) = find::anywhere(&call.place, &stop.what)? {
                let key = (dependent.repository.clone(), dependent.id.clone());
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                if is_work_ready(&dependent, &blocked_targets) {
                    let display = if dependent.repository == call.place.here {
                        dependent.id
                    } else {
                        format!("{}:{}", dependent.repository, dependent.id)
                    };
                    newly_ready_works.push(display);
                }
            }
        }
    }
    let opening = found.work.opening().map(|(_, opening)| opening);
    Ok((
        WorkCloseReport {
            id: found.id.clone(),
            event: event.event_id.to_string(),
            results: closing.results.iter().map(view::result).collect(),
            about: opening
                .map_or_default(|opening| view::about(&opening.targets, &found.repository)),
            rows: view::count(view::list(found), &closing.rows),
            current: closing.current,
            newly_ready_works,
            workflow_unstarted: closing.workflow_unstarted,
        },
        new,
    ))
}

pub(crate) fn run(args: &WorkCloseArgs) -> u8 {
    act::emit("canon works close", args.json, close(args), |report| {
        crate::say!(false, "closed {}: {}", report.id, report.results.join("; "));
        if report.workflow_unstarted == Some(true) {
            crate::say!(
                false,
                "warning: closed without a started workflow (opened before workflows.works_since)"
            );
        }
        if let Some(rows) = &report.rows {
            let mut extra = String::new();
            if rows.deferred > 0 {
                extra.push_str(&format!(", {} deferred", rows.deferred));
            }
            if rows.dropped > 0 {
                extra.push_str(&format!(", {} dropped", rows.dropped));
            }
            crate::say!(
                false,
                "rows: {} of {} done, {} not applicable{extra}, {} open",
                rows.done,
                rows.all,
                rows.not_applicable,
                rows.open
            );
        }
        if !report.newly_ready_works.is_empty() {
            crate::say!(
                false,
                "newly ready: {}",
                report.newly_ready_works.join(", ")
            );
        }
    })
}
