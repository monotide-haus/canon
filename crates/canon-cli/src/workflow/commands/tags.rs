//! The workflow tags of briefs and tagged records: which workflows a change follows, and the checks of a tag given to a
//! tagged command.

use std::collections::BTreeSet;
use std::path::Path;

use canon_model::files::brief::TouchEntry;
use canon_model::files::workflow::ScaleLevel;
use canon_model::{ChangeId, WorkflowEvent};
use canon_store::snapshot::Snapshot;
use canon_store::storage::LEDGER_ROOT;

use super::define::Definitions;
use super::record::{Context, Tag};
use super::status::change_tags;
use super::waivers::{released_by_waiver, valid_waived_triggers};
use crate::advisory::Tolerance;
use crate::cli_error::CliError;

// ------------------------------------------------------------------------------------------------ the gate

/// The `workflow:` frontmatter key of `change`'s brief, when present.
pub fn brief_workflow_tag(repo: &Path, change: &ChangeId) -> Option<String> {
    let path = crate::brief::canon_brief(repo, change)?;
    let text = canon_store::eio::read_to_string(&path).ok()?;
    canon_ingest::brief::parse(&text)
        .frontmatter
        .and_then(|frontmatter| frontmatter.tag)
        .and_then(|tag| tag.workflow)
}

/// The `workflow:` tag of `change`'s brief as its approval read it.
pub(crate) fn approved_workflow_tag(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
) -> Result<crate::delegation::ApprovedWorkflow, CliError> {
    let text = crate::brief::canon_brief(repo, change)
        .and_then(|path| canon_store::eio::read_to_string(&path).ok())
        .unwrap_or_default();
    let judge = crate::brief_bind::Judge::new(repo, change)?;
    let (states, _) = ctx.held_records()?;
    Ok(crate::delegation::approved_workflow(
        states, &judge, change, &text,
    ))
}

/// The paths `change`'s brief is held to by the workflow triggers (0.59), and of them the ones it no longer lists: its
/// frontmatter `touches:` names them, or, so that a later edit releases no trigger, what was read of it did (0.62).
pub fn brief_touched_paths(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
) -> Result<(Vec<String>, Vec<String>), CliError> {
    let Some(path) = crate::brief::canon_brief(repo, change) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let Ok(text) = canon_store::eio::read_to_string(&path) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mut touched = canon_ingest::brief::parse(&text)
        .frontmatter
        .map_or_default(|fm| fm.touched_paths);
    let judge = crate::brief_bind::Judge::new(repo, change)?;
    let (states, reviews) = ctx.held_records()?;
    let crate::delegation::Held::Read(Some(held)) =
        crate::delegation::held_touches(states, reviews, &judge, change, &text)
    else {
        return Ok((touched, Vec::new()));
    };
    let released: Vec<String> = held
        .into_iter()
        .filter_map(|entry| match entry {
            TouchEntry::Path(path) if !touched.contains(&path) => Some(path),
            _ => None,
        })
        .collect();
    touched.extend(released.iter().cloned());
    Ok((touched, released))
}

/// The paths that say which files are `change`'s own, for whom a trigger of a range asks ([`brief_touched_paths`]); `None`
/// when its brief is there and what it lists cannot be read, so that the change is asked.
pub(crate) fn claimed_paths(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
) -> Option<Vec<String>> {
    if let Some(path) = crate::brief::canon_brief(repo, change) {
        let text = canon_store::eio::read_to_string(&path).ok()?;
        if canon_ingest::brief::touches_unread(&canon_ingest::brief::parse(&text), &text) {
            return None;
        }
    }
    brief_touched_paths(repo, ctx, change)
        .ok()
        .map(|(touched, _)| touched)
}

/// The workflows `change` follows, in the order they are reported: the ones its scale level always runs, the `forced`
/// ones, the ones its events, tags and retirements name (a retired version nothing asks for left out), and its brief's.
pub(crate) fn followed_workflows(
    ctx: &Context<'_>,
    change: &ChangeId,
    events: &[WorkflowEvent],
    level: Option<&ScaleLevel>,
    forced: &BTreeSet<String>,
    brief: Option<String>,
) -> Vec<String> {
    let tags = change_tags(ctx, change);
    // A retired version is asked for only by a scale level, a trigger or the brief; its events and tags ask for nothing.
    // A closed version (only permitted on already shipped/adopted changes) is released unconditionally.
    let retirements = super::progress::retirements(events);
    let closures = super::progress::closures(events);
    // What cannot be read releases nothing.
    let asked = (!retirements.is_empty())
        .then(|| ctx.asked_for(change).ok())
        .flatten();
    let released: BTreeSet<&str> = retirements
        .keys()
        .copied()
        .filter(|old| {
            !forced.contains(*old) && asked.as_ref().is_some_and(|asked| !asked.asks(old))
        })
        .chain(closures.keys().copied())
        .collect();
    let mut followed: Vec<String> = Vec::new();
    for workflow in level
        .iter()
        .flat_map(|l| l.always.iter().map(|w| w.0.clone()))
        .chain(forced.iter().cloned())
        .filter(|workflow| !closures.contains_key(workflow.as_str()))
        .chain(
            events
                .iter()
                .filter_map(|e| e.workflow.clone())
                .chain(tags.iter().map(|t| t.workflow.clone()))
                .chain(retirements.values().filter_map(|e| e.successor.clone()))
                .chain(brief)
                .filter(|workflow| !released.contains(workflow.as_str())),
        )
    {
        if !followed.contains(&workflow) {
            followed.push(workflow);
        }
    }
    followed
}

/// What the handover check of a receiving step asks of `change` (0.62.3 F6, F7): the workflows it follows, and the ones
/// a waiver released from it. A requirement raised only by a pull request's files is not seen: no range is read here.
pub(crate) fn handover_workflows(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
) -> Result<(Vec<String>, BTreeSet<String>), CliError> {
    let events = ctx.change_events(change);
    let level = ctx.level(change)?;
    let brief = brief_workflow_tag(repo, change);
    let waived = valid_waived_triggers(&ctx.defs, &events);
    let (touched, _) = brief_touched_paths(repo, ctx, change)?;
    let forced: BTreeSet<String> =
        super::define::matching_triggers(&ctx.defs.config.triggers, &touched)
            .into_iter()
            .filter(|(trigger, _)| !waived.contains(&trigger.id))
            .flat_map(|(trigger, _)| trigger.require_workflows.iter().map(|w| w.0.clone()))
            .collect();
    let released = released_by_waiver(
        &ctx.defs,
        &waived,
        level.as_ref(),
        brief.as_deref(),
        &forced,
    )
    .into_keys()
    .map(str::to_string)
    .collect();
    let followed = followed_workflows(ctx, change, &events, level.as_ref(), &forced, brief);
    Ok((followed, released))
}

/// The check of a tag given to a tagged command (module doc of [`super::record`]). `tolerance` is the command's: what
/// the levels of the rules, and advisory mode, let its record past.
pub fn check_tag(
    repo: &Path,
    workflow: Option<&str>,
    step: Option<&str>,
    changes: &[ChangeId],
    tolerance: &mut Tolerance<'_>,
) -> Result<Option<(String, String)>, CliError> {
    let records = Snapshot::new(&repo.join(LEDGER_ROOT));
    check_tag_over(repo, &records, workflow, step, changes, tolerance)
}

/// [`check_tag`] over `records` of the repository's ledger, for who holds those the changes turn on (#374).
pub(crate) fn check_tag_over(
    repo: &Path,
    records: &Snapshot,
    workflow: Option<&str>,
    step: Option<&str>,
    changes: &[ChangeId],
    tolerance: &mut Tolerance<'_>,
) -> Result<Option<(String, String)>, CliError> {
    super::record::check_tag(
        repo,
        records,
        &Tag {
            workflow: workflow.map(str::to_string),
            step: step.map(str::to_string),
        },
        changes,
        tolerance,
    )
}

fn earliest_in_kind(
    records: &Snapshot,
    kind: canon_model::envelope::RecordKind,
    change: &ChangeId,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let read = records.ledger(kind).ok()?;
    read.records
        .iter()
        .filter(|raw| {
            raw.0.get("change_id").and_then(serde_json::Value::as_str) == Some(change.as_str())
        })
        .filter_map(|raw| {
            raw.0
                .get("at")
                .and_then(serde_json::Value::as_str)
                .and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok())
        })
        .min()
}

/// Whether `change` was created before `workflows.works_since` (0.78.0):
/// inspects the earliest RFC 3339 timestamp across:
/// 1. `RecordKind::Change` ledger records for `change`,
/// 2. `.canon/changes/<change>/authors.jsonl` entries,
/// 3. other ledger records (`ChangeState`, `WorkflowEvent`, `Review`, `Finding`) for `change`,
/// 4. the earliest git commit touching `.canon/changes/<change>/brief.md` via `GitCall`.
///
/// Returns `true` only when a concrete creation timestamp is found and is strictly `< works_since`.
/// A newly written uncommitted change or one created at/after `works_since` returns `false`.
fn created_before_works_since(
    repo: &Path,
    records: &Snapshot,
    change: &ChangeId,
    works_since: chrono::DateTime<chrono::Utc>,
) -> bool {
    let mut earliest = earliest_in_kind(records, canon_model::envelope::RecordKind::Change, change);

    let authors = crate::authors::read(repo, change);
    if let Some(at) = authors
        .list
        .iter()
        .filter_map(|entry| entry.at.parse::<chrono::DateTime<chrono::Utc>>().ok())
        .min()
    {
        earliest = Some(earliest.map_or(at, |cur| cur.min(at)));
    }

    if earliest.is_none_or(|at| at >= works_since)
        && let Some(at) = [
            canon_model::envelope::RecordKind::ChangeState,
            canon_model::envelope::RecordKind::WorkflowEvent,
            canon_model::envelope::RecordKind::Review,
            canon_model::envelope::RecordKind::Finding,
        ]
        .into_iter()
        .filter_map(|kind| earliest_in_kind(records, kind, change))
        .min()
    {
        earliest = Some(earliest.map_or(at, |cur| cur.min(at)));
    }

    if earliest.is_none_or(|at| at >= works_since) {
        let rel = format!(
            "{}/{}/brief.md",
            canon_model::paths::CHANGES_DIR,
            change.as_str()
        );
        if let Some(at) = earliest_brief_git_commit(repo, &rel) {
            earliest = Some(earliest.map_or(at, |cur| cur.min(at)));
        }
    }

    earliest.is_some_and(|at| at < works_since)
}

/// Process-local batch cache of earliest git commit timestamp per `(repo_dir, brief_rel_path)`
/// so evaluating many briefs in one run avoids repeated `git log` forks (0.79 P2).
fn earliest_brief_git_commit(repo: &Path, rel: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    type BriefCommitKey = (std::path::PathBuf, String);
    type BriefCommitCache = HashMap<BriefCommitKey, Option<chrono::DateTime<chrono::Utc>>>;

    static CACHE: OnceLock<Mutex<BriefCommitCache>> = OnceLock::new();
    let key = (repo.to_path_buf(), rel.to_string());
    let map = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = map.lock()
        && let Some(hit) = guard.get(&key)
    {
        return *hit;
    }
    let computed = canon_store::git::GitCall::new(repo)
        .args(["log"])
        .args(canon_store::code_commit::records_ref())
        .args(["--reverse", "--format=%cI", "--", rel])
        .run()
        .ok()
        .and_then(|out| {
            out.stdout_trimmed()
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .and_then(|line| line.parse::<chrono::DateTime<chrono::Utc>>().ok())
        });
    if let Ok(mut guard) = map.lock() {
        guard.insert(key, computed);
    }
    computed
}

/// The `workflow:` and `step:` frontmatter keys of `change`'s brief (F3), for `canon briefs check` and every reader
/// that judges a brief through it. A brief still awaiting its answer is checked like a tag (required mode, version,
/// step, judgement, order) unless `workflows.works_since` is configured and the change was created before it (0.78.0);
/// an approved brief or a pre-`works_since` unapproved brief is checked only for a workflow and step that still
/// resolve, so enabling `workflows.required` or raising `workflows.min_versions` never turns older unapproved briefs
/// `unreadable` or forces re-approval. `tolerance` is that of the write the brief is read for (`canon reviews brief`);
/// checking or approving a brief answers by the levels alone.
pub fn check_brief_tag(
    repo: &Path,
    records: &Snapshot,
    change: &ChangeId,
    text: &str,
    approved: bool,
    tolerance: &mut Tolerance<'_>,
) -> Result<(), CliError> {
    let tag = canon_ingest::brief::parse(text)
        .frontmatter
        .and_then(|frontmatter| frontmatter.tag)
        .map_or_else(Tag::default, |tag| Tag {
            workflow: tag.workflow,
            step: tag.step,
        });
    // The refusal names the frontmatter keys, not the flags of a tagged command; `briefs check` has no such argument,
    // so the refusal carries no field.
    let spell = |message: &str| {
        format!(
            "the brief's frontmatter: {}",
            message
                .replace("--workflow", "`workflow:`")
                .replace("--step", "`step:`")
        )
    };
    let in_brief = |error: CliError| {
        let mut renewed = crate::cli_error::refused(error.code(), spell(error.message()))
            .expected(error.expected_values().iter().cloned());
        if let Some(reason) = error.reason_name() {
            renewed = renewed.reason(reason);
        }
        renewed.hint(atip::Hint::text(format!(
            "set `workflow: <id>@<version>` and `step: <step-id>` in the frontmatter of the brief of `{}`{} to a defined workflow and step (`canon workflows get <id>@<version>` lists its steps), then run the command again",
            change.as_str(),
            crate::served::in_brief(change.as_str())
        )))
    };
    let grandfathered = !approved
        && super::define::config(repo)?
            .works_since
            .is_some_and(|since| created_before_works_since(repo, records, change, since));
    if !approved && !grandfathered {
        return tolerance
            .spelled(spell, |tolerance| {
                super::record::check_tag(
                    repo,
                    records,
                    &tag,
                    std::slice::from_ref(change),
                    tolerance,
                )
            })
            .map(drop)
            // Where no level can be told, that is what refuses, and not the frontmatter.
            .map_err(|error| match tolerance.levels() {
                Err(unreadable) => unreadable,
                Ok(_) => in_brief(error),
            });
    }
    match (&tag.workflow, &tag.step) {
        (Some(workflow), Some(step)) => {
            let defs = Definitions::load(repo)?;
            let effective = defs.resolve(workflow).map_err(in_brief)?;
            Definitions::step(effective, step)
                .map(drop)
                .map_err(in_brief)
        }
        _ => Ok(()),
    }
}
