//! Whether the workflow a work needs was started before `canon works close` ends it: which kinds of work need one, which
//! changes and repositories the work is delivered in, and what stands for a build that calls itself a fix.

use std::path::Path;

use canon_model::work_event::{Deliverable, ResultPlace, WorkKind, WorkOpening, WorkResult};
use canon_model::{ChangeId, EvidenceRecord, RecordKind, WorkflowEvent, WorkflowEventKind, paths};
use canon_store::git_tier::GitTier;
use canon_store::tier::{Tier, TierQuery};

use super::arguments::at;
use super::close::is_qualified_commit;
use super::compare::{ItemRef, is_repository};
use super::find::Found;
use super::place::Place;
use crate::cli::works::WorkCloseArgs;
use crate::cli_error::{CliError, refused};

/// Whether a work of this kind closes only with a started workflow. What a documentation delivers is text: the checks of the
/// repository judged it before it was merged, and the section it is about stays not built ([`super::item_state::design`]). One
/// that delivers code of the design as well builds, whatever it is called.
fn needs_workflow(opening: &WorkOpening, results: &[WorkResult]) -> bool {
    let is_of_design =
        |target: &String| super::item_state::design::is_design(&ItemRef::parse(target, "").item);
    match opening.work_kind {
        WorkKind::Build => true,
        WorkKind::Documentation => {
            opening.targets.iter().any(is_of_design) && delivers_code(results)
        }
        WorkKind::Fix
        | WorkKind::Research
        | WorkKind::Experiment
        | WorkKind::Proof
        | WorkKind::Survey => false,
    }
}

/// Whether `results` hold code that was not passed on to another work.
fn delivers_code(results: &[WorkResult]) -> bool {
    results.iter().any(|result| {
        result.row == Deliverable::Code && !matches!(result.is, ResultPlace::PassedTo(_))
    })
}

fn push_unique_change(out: &mut Vec<ChangeId>, change: ChangeId) {
    if !out.contains(&change) {
        out.push(change);
    }
}

fn evidence_changes(repo: &Path, reference: &str) -> Vec<ChangeId> {
    let mut out = Vec::new();
    let ledger_root = repo.join(paths::LEDGER_DIR);
    let mut dirs = Vec::new();
    if ledger_root.is_dir() {
        dirs.push(ledger_root.clone());
    }
    let staging = crate::gate::evidence_staging_dir(&ledger_root);
    if staging.is_dir() {
        dirs.push(staging);
    }
    let flows = crate::brief_check::FlowChangesIndex::lazy();
    let mut collect_from = |raw: &canon_model::RawRecord| {
        let mut matched = false;
        if let Ok(resolved) = canon_store::partition::resolve_name(RecordKind::Evidence, &raw.0) {
            let stem = resolved.stem();
            if stem == reference || format!("{stem}.json") == reference {
                matched = true;
            }
        }
        let Ok(record) = serde_json::from_value::<EvidenceRecord>(raw.0.clone()) else {
            return;
        };
        if !matched && let Some(digest) = record.envelope.digest.as_deref() {
            let hex = digest.strip_prefix("sha256:").unwrap_or(digest);
            let needle = reference.strip_prefix("sha256:").unwrap_or(reference);
            if digest == reference
                || hex == needle
                || (needle.len() >= 12 && hex.starts_with(needle))
            {
                matched = true;
            }
        }
        if !matched && let Some(sha) = record.evidence_sha.as_ref().map(canon_model::Sha::as_str) {
            let needle = reference.strip_prefix("sha256:").unwrap_or(reference);
            if sha == needle || (needle.len() >= 12 && sha.starts_with(needle)) {
                matched = true;
            }
        }
        if !matched {
            matched = record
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
                    .is_some_and(|id| id.as_str() == reference);
        }
        if !matched {
            return;
        }
        if let Some(task_id) = record.task_id.as_ref() {
            let slug = task_id
                .as_str()
                .split_once('#')
                .map_or(task_id.as_str(), |(change, _)| change);
            if let Ok(change) = ChangeId::parse(slug) {
                push_unique_change(&mut out, change);
            }
        }
        if let (Some(project_id), Some(scenario_id)) =
            (record.project_id.as_ref(), record.scenario_id.as_ref())
        {
            for change in flows.changes_of(repo, project_id, scenario_id) {
                push_unique_change(&mut out, change.clone());
            }
        }
    };
    for dir in dirs {
        let tier = GitTier::new(dir);
        if let Ok(read) = tier.read(&TierQuery::kind(RecordKind::Evidence)) {
            for raw in &read.records {
                collect_from(raw);
            }
        }
        if let Ok(history) = tier.read_history(RecordKind::Evidence) {
            for raw in &history.records {
                collect_from(raw);
            }
        }
    }
    out
}

pub(crate) fn candidate_changes(
    repo: &Path,
    opening: &WorkOpening,
    results: &[WorkResult],
    explicit: Option<&ChangeId>,
) -> Vec<ChangeId> {
    if let Some(change) = explicit {
        return vec![change.clone()];
    }
    let mut out = Vec::new();
    for target in &opening.targets {
        if let Some(slug) = target.strip_prefix("change:") {
            if let Ok(change) = ChangeId::parse(slug) {
                push_unique_change(&mut out, change);
            }
        } else if let Some((head, item)) = target.split_once('#') {
            let source = head.rsplit_once(':').map_or(head, |(_, source)| source);
            if source == "changes"
                && let Ok(change) = ChangeId::parse(item)
            {
                push_unique_change(&mut out, change);
            }
        }
    }
    let mut commits: Vec<&str> = Vec::new();
    for result in results {
        match &result.is {
            ResultPlace::Evidence(reference) => {
                for change in evidence_changes(repo, reference) {
                    push_unique_change(&mut out, change);
                }
            }
            ResultPlace::Reference(value) | ResultPlace::Decision(value) => {
                if let Ok(pr_ref) = crate::links::parse_pull_request(value)
                    && let Ok(linked) = crate::links::for_pull_request(repo, &pr_ref, &[])
                {
                    for change in linked.changes {
                        push_unique_change(&mut out, change);
                    }
                }
                if is_qualified_commit(value)
                    && let Some((_, sha)) = value.split_once('@')
                {
                    commits.push(sha);
                }
            }
            ResultPlace::Commit(sha) => commits.push(sha.as_str()),
            ResultPlace::File(_) | ResultPlace::PassedTo(_) => {}
        }
    }
    if (!commits.is_empty() || !opening.branches.is_empty())
        && repo.join(paths::CHANGES_DIR).is_dir()
        && let Ok(slugs) = crate::change_read::change_ids(repo)
    {
        for slug in slugs {
            let Ok(links) = crate::links::load(repo, slug.as_str()) else {
                continue;
            };
            let matched = links.links.iter().any(|link| match link.kind {
                crate::links::LinkKind::Commit => commits.iter().any(|sha| {
                    let tail = link.url.rsplit('/').next().unwrap_or("");
                    !tail.is_empty()
                        && (tail == *sha
                            || (tail.len() >= 7 && sha.starts_with(tail))
                            || (sha.len() >= 7 && tail.starts_with(*sha)))
                }),
                crate::links::LinkKind::Branch => opening
                    .branches
                    .iter()
                    .any(|branch| branch_link_matches(&link.url, branch)),
                crate::links::LinkKind::PullRequest => false,
            });
            if matched {
                push_unique_change(&mut out, slug);
            }
        }
    }
    out
}

fn branch_link_matches(link_url: &str, branch: &str) -> bool {
    let clean = link_url
        .split(['?', '#'])
        .next()
        .unwrap_or(link_url)
        .trim_end_matches('/');
    let Some((repo_prefix, link_branch)) = clean
        .split_once("/tree/")
        .or_else(|| clean.split_once("/src/branch/"))
    else {
        return false;
    };
    if link_branch.is_empty() {
        return false;
    }
    if let Some((expected_repo, expected_branch)) = branch.split_once(':') {
        !expected_branch.is_empty()
            && link_branch == expected_branch
            && repo_prefix.ends_with(&format!("/{expected_repo}"))
    } else {
        link_branch == branch
    }
}

fn read_workflow_events(repo: &Path) -> Result<Vec<WorkflowEvent>, CliError> {
    let ledger_root = repo.join(paths::LEDGER_DIR);
    if !ledger_root.is_dir() {
        return Ok(Vec::new());
    }
    let tier = GitTier::new(ledger_root);
    let read = tier
        .read(&TierQuery::kind(RecordKind::WorkflowEvent))
        .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
    read.records
        .iter()
        .map(|raw| {
            serde_json::from_value::<WorkflowEvent>(raw.0.clone()).map_err(|e| {
                crate::read_cause::repo_error(format!("malformed workflow_event record: {e}"))
            })
        })
        .collect()
}

/// Structural thresholds for detecting new-feature work disguised as `work_kind: fix`.
/// Strictly structural (new non-test source files + added non-test lines, or unshipped linked subject) — never prose word matching.
const FIX_GUARD_MIN_NEW_FILES: usize = 3;
const FIX_GUARD_MIN_NEW_LINES: usize = 200;

fn is_non_test_source_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    !(lower.starts_with(".canon/")
        || lower.ends_with(".md")
        || lower.ends_with(".txt")
        || lower.ends_with(".lock")
        || lower.ends_with(".json")
        || lower.contains("/tests/")
        || lower.starts_with("tests/")
        || lower.contains("__tests__")
        || lower.contains(".test.")
        || lower.contains(".spec.")
        || lower.ends_with("_test.rs")
        || lower.ends_with("_test.go"))
}

/// Checks purely structural signals that a `fix` work introduced a new feature without a started workflow.
/// Returns `Some(reason)` when the structural guard trips, or `None` for normal fixes.
fn structural_fix_feature_signal(
    place: &Place,
    results: &[WorkResult],
    candidates: &[ChangeId],
) -> Option<String> {
    // Signal 1: linked change belongs to a subject that has never been `shipped` or `adopted`
    // (still in `proposed`, `specced`, `building`, or `verifying`).
    let ledger = place.repo.join(paths::LEDGER_DIR);
    if !candidates.is_empty() && ledger.is_dir() {
        let snapshot = canon_store::snapshot::Snapshot::new(&ledger);
        let mut change_subjects: std::collections::HashMap<
            String,
            std::collections::BTreeSet<String>,
        > = std::collections::HashMap::new();
        if let Ok(read) = snapshot.ledger(RecordKind::Change) {
            for raw in &read.records {
                let Some(cid) = raw.0.get("change_id").and_then(|v| v.as_str()) else {
                    continue;
                };
                if let Some(sids) = raw.0.get("subject_ids").and_then(|v| v.as_array()) {
                    for sid in sids.iter().filter_map(|v| v.as_str()) {
                        change_subjects
                            .entry(cid.to_string())
                            .or_default()
                            .insert(sid.to_string());
                    }
                }
                if let Some(sid) = raw.0.get("subject_id").and_then(|v| v.as_str()) {
                    change_subjects
                        .entry(cid.to_string())
                        .or_default()
                        .insert(sid.to_string());
                }
            }
        }
        let mut subject_states: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        if let Ok(read) = snapshot.ledger(RecordKind::Subject) {
            for raw in &read.records {
                let Some(sid) = raw.0.get("subject_id").and_then(|v| v.as_str()) else {
                    continue;
                };
                if let Some(st) = raw.0.get("status").and_then(|v| v.as_str()) {
                    subject_states
                        .entry(sid.to_string())
                        .or_default()
                        .push(st.to_string());
                }
                if let Some(cids) = raw.0.get("change_ids").and_then(|v| v.as_array()) {
                    for cid in cids.iter().filter_map(|v| v.as_str()) {
                        change_subjects
                            .entry(cid.to_string())
                            .or_default()
                            .insert(sid.to_string());
                    }
                }
            }
        }
        for cid in candidates {
            if let Some(sids) = change_subjects.get(cid.as_str()) {
                for sid in sids {
                    if let Some(states) = subject_states.get(sid) {
                        let ever_shipped = states
                            .iter()
                            .any(|s| matches!(s.as_str(), "shipped" | "adopted"));
                        let pre_ship = states.iter().any(|s| {
                            matches!(
                                s.as_str(),
                                "proposed" | "specced" | "building" | "verifying"
                            )
                        });
                        if !ever_shipped && pre_ship {
                            let latest = states.last().map_or("unshipped", String::as_str);
                            return Some(format!(
                                "linked change `{}` targets subject `{sid}` which is still `{latest}` (never shipped); new-feature work cannot bypass `workflows.required` as `work_kind: fix`",
                                cid.as_str()
                            ));
                        }
                    }
                }
            }
        }
    }

    // Signal 2: delivered commit(s) add >= 3 brand-new non-test source files AND >= 200 added lines.
    if place.is_without_code() {
        return None;
    }
    let mut new_files: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut new_lines: usize = 0;
    for result in results {
        let ResultPlace::Commit(sha) = &result.is else {
            continue;
        };
        let Ok(out) = canon_store::git::GitCall::new(&place.repo)
            .args([
                "diff-tree",
                "--root",
                "-m",
                "--first-parent",
                "--no-commit-id",
                "-r",
                "--numstat",
                "--diff-filter=A",
                sha,
            ])
            .run()
        else {
            continue;
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            let mut cols = line.split('\t');
            let (Some(added_str), Some(_deleted_str), Some(path)) =
                (cols.next(), cols.next(), cols.next())
            else {
                continue;
            };
            if !is_non_test_source_path(path) {
                continue;
            }
            if let Ok(added) = added_str.parse::<usize>()
                && new_files.insert(path.to_string())
            {
                new_lines = new_lines.saturating_add(added);
            }
        }
    }
    if new_files.len() >= FIX_GUARD_MIN_NEW_FILES && new_lines >= FIX_GUARD_MIN_NEW_LINES {
        return Some(format!(
            "delivered commit(s) add {} new non-test source file(s) (+{new_lines} lines), exceeding structural `fix` scope (>= {FIX_GUARD_MIN_NEW_FILES} new files and >= {FIX_GUARD_MIN_NEW_LINES} added lines) without a started workflow",
            new_files.len()
        ));
    }
    None
}

/// Checks whether any change in `candidates` has a started workflow in `repo`, refusing illegal skips of non-skippable steps.
fn check_repo_changes_started(
    repo: &Path,
    is_local: bool,
    candidates: &[ChangeId],
) -> Result<bool, CliError> {
    if candidates.is_empty() {
        return Ok(false);
    }
    let events = read_workflow_events(repo)?;
    let mut defs: Option<Option<crate::workflow::define::Definitions>> = None;
    let mut any_started = false;

    for change_id in candidates {
        let change_events: Vec<WorkflowEvent> = events
            .iter()
            .filter(|e| e.change_id == *change_id)
            .cloned()
            .collect();
        if change_events.is_empty() {
            continue;
        }
        if defs.is_none() {
            defs = Some(if is_local {
                Some(crate::workflow::define::Definitions::load(repo)?)
            } else {
                crate::workflow::define::Definitions::load(repo).ok()
            });
        }
        if let Some(Some(loaded)) = defs.as_ref() {
            let level = loaded
                .scale
                .as_ref()
                .and_then(|s| s.def.as_ref())
                .and_then(|scale| crate::workflow::progress::judged_level(&change_events, scale));
            let retirements = crate::workflow::progress::retirements(&change_events);
            let closures = crate::workflow::progress::closures(&change_events);
            let mut workflows: Vec<&str> = change_events
                .iter()
                .filter_map(|e| e.workflow.as_deref())
                .collect();
            workflows.sort_unstable();
            workflows.dedup();
            for wf in workflows {
                if retirements.contains_key(wf) || closures.contains_key(wf) {
                    continue;
                }
                let Some(effective) = loaded.effective.get(wf) else {
                    continue;
                };
                let selection = crate::workflow::progress::selected(effective, level);
                for settled in crate::workflow::progress::settling(effective, &change_events) {
                    if settled.event.event == WorkflowEventKind::Skip
                        && selection.contains(&settled.step.id)
                        && !settled.step.skippable
                        && settled.step.not_needed_when.is_none()
                    {
                        return Err(at(
                            refused(
                                "WORKFLOW_STEP_CONFLICT",
                                format!(
                                    "change `{}` skipped non-skippable step `{}` in `{}`",
                                    change_id.as_str(),
                                    settled.step.id,
                                    effective.workflow
                                ),
                            )
                            .reason("WORKFLOW_STEP_NOT_SKIPPABLE"),
                            "/change",
                        )
                        .hint(atip::Hint::text(
                            "complete the required step with `canon workflows done` before closing the work",
                        )));
                    }
                }
            }
        }
        let started = crate::workflow::waivers::counted(&change_events).any(|e| {
            matches!(e.event, WorkflowEventKind::Judge | WorkflowEventKind::Done)
                || crate::workflow::waivers::waived_trigger(e).is_some()
        });
        if started {
            any_started = true;
        }
    }
    Ok(any_started)
}

/// The repository a reference is of: of `<owner>/<name>#<number>`, of `<owner>/<name>@<commit>`, and of an address on github.com.
fn repository_of(reference: &str) -> Option<String> {
    if let Some(item) = ItemRef::issue(reference) {
        return Some(item.repository);
    }
    if is_qualified_commit(reference) {
        return reference.split_once('@').map(|(name, _)| name.to_string());
    }
    let path = reference.strip_prefix("https://github.com/")?;
    let mut parts = path.split(['/', '?', '#']);
    let name = format!("{}/{}", parts.next()?, parts.next()?);
    is_repository(&name).then_some(name)
}

/// Other covered repositories referenced by a work's `for_repositories`, targets, or delivered PRs/commits.
fn referenced_repos(place: &Place, opening: &WorkOpening, results: &[WorkResult]) -> Vec<String> {
    let mut repos = Vec::new();
    let mut push = |name: &str| {
        let name = name.strip_suffix(".git").unwrap_or(name);
        if !name.is_empty()
            && !name.eq_ignore_ascii_case("none")
            && !name.eq_ignore_ascii_case(&place.here)
            && is_repository(name)
            && !repos
                .iter()
                .any(|seen: &String| seen.eq_ignore_ascii_case(name))
        {
            repos.push(name.to_string());
        }
    };
    for result in results {
        match &result.is {
            ResultPlace::Reference(value) | ResultPlace::Decision(value) => {
                if let Some(repository) = repository_of(value) {
                    push(&repository);
                }
            }
            _ => {}
        }
    }
    if let Some(for_repos) = opening.for_repositories.as_deref() {
        for repo in for_repos {
            push(repo);
        }
    }
    for target in &opening.targets {
        let parsed = ItemRef::parse(target, &place.here);
        if !parsed.repository.is_empty() {
            push(&parsed.repository);
        }
    }
    repos
}

/// The repositories a work of a hub without code is delivered in, when none of them asks for a workflow: each either does not
/// set `workflows.required: true` or is none that the caller may read on this server. Of the two last nothing tells them
/// apart. None at all for a work that names none and delivers no code. `None` when one asks, and when the work has code of
/// which nobody can say where it is.
fn repositories_without_workflows(
    place: &Place,
    opening: &WorkOpening,
    results: &[WorkResult],
) -> Result<Option<Vec<String>>, CliError> {
    let is_code_of_nowhere = |result: &WorkResult| {
        result.row == Deliverable::Code
            && match &result.is {
                ResultPlace::PassedTo(_) => false,
                ResultPlace::Reference(value) => repository_of(value).is_none(),
                _ => true,
            }
    };
    if results.iter().any(is_code_of_nowhere) {
        return Ok(None);
    }
    let repositories = referenced_repos(place, opening, results);
    // code of the hub itself, which holds none
    if repositories.is_empty() && delivers_code(results) {
        return Ok(None);
    }
    for name in &repositories {
        let mut readable = place.covered.iter().filter(|held| held.readable);
        let asks = match readable.find(|held| held.name.eq_ignore_ascii_case(name)) {
            Some(held) => match held.path.as_deref() {
                Some(path) => crate::workflow::define::config(path)?.required,
                None => true,
            },
            None => false,
        };
        if asks {
            return Ok(None);
        }
    }
    Ok(Some(repositories))
}

/// Enforces that qualifying works (`build`) have a started workflow
/// when `canon.yaml` sets `workflows.required: true` (0.77.1), plus structural `fix`-vs-new-feature guard (0.79).
///
/// Supports cross-repo workflow verification via `--change <owner>/<repo>:<slug>` and automatic target-repo
/// resolution when closing works in a records-only hub repository (`without_code`) (0.83). Such a hub asks for a workflow
/// only where a repository the work is delivered in asks for one, and for code of which nobody can say where it is.
///
/// Returns `Ok(None)` when allowed normally, `Ok(Some(warning))` when the work was opened before
/// `workflows.works_since` or no repository it is delivered in asks for a workflow, and closes with
/// `workflow_unstarted: true` recorded, or `Err` when refused.
pub(crate) fn check_workflow_started(
    place: &Place,
    found: &Found,
    opening: &WorkOpening,
    results: &[WorkResult],
    args: &WorkCloseArgs,
) -> Result<Option<String>, CliError> {
    let config = crate::workflow::define::config(&place.repo)?;
    if !config.required {
        return Ok(None);
    }
    if let Some(cref) = args.change.as_ref()
        && let Some(target_repo) = cref.repo.as_deref()
    {
        let Some(target_path) = place.repo_path(target_repo) else {
            return Err(at(
                refused(
                    "WORKFLOW_REQUIRED",
                    format!(
                        "work {} names `{}` in repository `{target_repo}`, which is not readable or not covered by this server",
                        found.id,
                        cref.display()
                    ),
                ),
                "/change",
            )
            .hint(atip::Hint::text(
                "pass `--change <owner>/<repo>:<slug>` for a readable covered repository, or run `canon works close` inside the target repository",
            )));
        };
        if check_repo_changes_started(
            target_path,
            target_path == place.repo,
            std::slice::from_ref(&cref.change),
        )? {
            return Ok(None);
        }
        let reason = format!(
            "work {} (`{}`) names change `{}` with no started workflow (`canon.yaml` sets `workflows.required: true`)",
            found.id,
            opening.work_kind.as_str(),
            cref.display()
        );
        if let Some(since) = config.works_since
            && found.work.opened_at().is_some_and(|opened| opened < since)
        {
            return Ok(Some(format!(
                "{reason}; work was opened before `workflows.works_since` ({}), so closing proceeds and records `workflow_unstarted: true`",
                since.to_rfc3339()
            )));
        }
        return Err(at(refused("WORKFLOW_REQUIRED", reason), "/change").hint(atip::Hint::text(
            "start a workflow for this change (`canon workflows judge <slug> ...`, `canon workflows done <slug> ...`) in the target repository before closing the work",
        )));
    }

    let explicit_local = args.change.as_ref().map(|c| &c.change);
    let candidates = candidate_changes(&place.repo, opening, results, explicit_local);
    let fix_signal = if opening.work_kind == WorkKind::Fix && args.change.is_none() {
        structural_fix_feature_signal(place, results, &candidates)
    } else {
        None
    };
    if !needs_workflow(opening, results) && args.change.is_none() && fix_signal.is_none() {
        return Ok(None);
    }
    if check_repo_changes_started(&place.repo, true, &candidates)? {
        return Ok(None);
    }
    if place.is_without_code() {
        for repo_name in referenced_repos(place, opening, results) {
            if let Some(target_path) = place.repo_path(&repo_name) {
                let target_candidates =
                    candidate_changes(target_path, opening, results, explicit_local);
                if check_repo_changes_started(target_path, false, &target_candidates)? {
                    return Ok(None);
                }
            }
        }
        if args.change.is_none()
            && let Some(without) = repositories_without_workflows(place, opening, results)?
        {
            let why = if without.is_empty() {
                "it names no repository and delivers no code".to_string()
            } else {
                format!(
                    "`{}` sets no `workflows.required: true`, or is none you may read on this server",
                    without.join("`, `")
                )
            };
            return Ok(Some(format!(
                "no workflow applied to work {}: {why}, so closing proceeds and records `workflow_unstarted: true`",
                found.id
            )));
        }
    }

    let reason = if let Some(signal) = fix_signal {
        format!("work {} (`fix`): {signal}", found.id)
    } else if candidates.is_empty() {
        format!(
            "work {} (`{}`) has no linked change with a started workflow (`canon.yaml` sets `workflows.required: true`)",
            found.id,
            opening.work_kind.as_str()
        )
    } else {
        let names = candidates
            .iter()
            .map(|c| format!("`{}`", c.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "work {} (`{}`) names change(s) {names} with no started workflow (`canon.yaml` sets `workflows.required: true`)",
            found.id,
            opening.work_kind.as_str()
        )
    };
    if let Some(since) = config.works_since
        && found.work.opened_at().is_some_and(|opened| opened < since)
    {
        return Ok(Some(format!(
            "{reason}; work was opened before `workflows.works_since` ({}), so closing proceeds and records `workflow_unstarted: true`",
            since.to_rfc3339()
        )));
    }
    Err(at(refused("WORKFLOW_REQUIRED", reason), "/change").hint(atip::Hint::text(
        "start a workflow for this work (`canon changes create <slug>`, `canon workflows judge <slug> ...`, `canon workflows done <slug> ...`) and pass `--change <slug>` (or `--change <owner>/<repo>:<slug>`), or link the delivered pull request with `canon changes link <slug> --url <pr>`",
    )))
}
