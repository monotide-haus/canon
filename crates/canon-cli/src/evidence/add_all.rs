//! `canon evidence add-all`: one record per owner of a report's cases, staged and promoted as one batch.

use super::args::{EvidenceArgs, normalized_strings, warn_unmatched_surface_refs};
use super::briefs::{
    BriefHold, BriefRefusal, all_held, allow_briefs, brief_override_of, carried_among, holds_of,
    overrides_of, say_held_back, say_override, unapproved,
};
use super::own_looks::{own_look_line, own_look_refusal, own_looks, say_looked_at};
use super::record::{committed, record_body, repeats_of_latest, with_proof_of};
use super::report::{EvidenceAddReport, EvidenceRecordEntry, SkippedCase};
use super::stale_reviews::{print_stale_reviews, stale_review_notices};
use super::unnamed_scenarios::{say_unnamed, unnamed_scenarios};
use super::{
    bind_refusal, fabricated, load_gate_context_refreshed, steps_digests, verdict_slug, with_reason,
};
use crate::advisory::Tolerance;
use crate::brief::Carried;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::gate::evidence_staging_dir;
use canon_gate::lint::RuleId;
use canon_gate::{GateCtx, scan_note_text};
use canon_model::{Actor, ChangeId, Envelope, EvidenceRecord, RawRecord, RecordKind, ScenarioId};
use canon_store::git_tier::GitTier;
use canon_store::storage::Attachments;
use canon_store::tier::Tier;
use canon_store::tier::{RawWrite, StoredRecord};
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// `canon evidence add-all` (0.18 D1): one record per indexed
/// scenario of `--project` that owns a case in the reports
/// ([`crate::evidence_attach::read_batch`]), each with its own
/// cases and its own verdict (`--verdict` when given, else derived from
/// its cases). The checks of the whole batch run first and refuse all of
/// it: the fabrication scan and a claimed `faithful` verdict over any
/// failed case. A scenario whose own briefs refuse it (0.48: unapproved,
/// changed after approval, or in the 0.30 format) is skipped, named in
/// `data.briefSkipped` and `BRIEF_SCENARIO_SKIPPED`, and the rest are
/// recorded; so is one whose recorder looked at a fix that waits for its
/// evidence (0.68, `data.lookSkipped`, `EVIDENCE_SCENARIO_SKIPPED`). When
/// every scenario is skipped the batch is refused and writes nothing. The records share the stored report blob and
/// `--artifact` files. Prints one line per record, then each unindexed
/// scenario id it skipped, then any review the batch makes stale.
pub(crate) fn run_add_all(
    repo: &Path,
    args: &EvidenceArgs,
    promote: bool,
    attachments: Attachments,
) -> u8 {
    let operation = args.command();
    let project_id = args
        .project_id
        .as_ref()
        .expect("`evidence add-all` requires --project, checked by check_all_scenarios_flags");
    // `--from-ci` (0.40): the environment and the work tree are judged before anything is read or written. The
    // record's code is the work tree the tests ran in, so it must be HEAD's (`--rev` and `--verdict` are refused
    // with `--from-ci` by the command's rules).
    let ci_env = if args.from_ci {
        let env = match crate::ci_env::read(|name| std::env::var(name).ok()) {
            Ok(env) => env,
            Err(error) => return error.emit(operation, args.json),
        };
        if args.commit.worktree_dirty {
            return crate::cli_error::refused("CI_WORKTREE_CONFLICT", "--from-ci records the work tree the tests ran in, and its code differs from HEAD's: a CI record of code no commit holds can never be told current; no record is written").hint(atip::Hint::text(format!("the usual cause is a report file git does not ignore (an untracked junit.xml changes the code tree): {}list it in `code.exclude` of {}, and record again on a clean checkout", crate::served::or("write the report to a gitignored directory or under .canon/, or ", ""), crate::served::place("canon.yaml", "canon.yaml"))))
                .emit(operation, args.json);
        }
        Some(env)
    } else {
        None
    };
    let scoped_artifacts: Vec<(String, PathBuf)> = args
        .artifacts
        .iter()
        .filter_map(|value| {
            let (scope, path) = crate::evidence_attach::parse_artifact(value);
            scope.map(|scope| (scope, path))
        })
        .collect();
    let read = match crate::evidence_attach::read_batch(&crate::evidence_attach::BatchRequest {
        repo,
        scoped_artifacts: &scoped_artifacts,
        reports: &args.reports,
        verdict: args.verification,
        max_bytes: args
            .max_artifact_mib
            .saturating_mul(canon_gate::artifact_store::MIB),
    }) {
        Ok(read) => read,
        Err(error) => {
            return bind_refusal(&error).emit(operation, args.json);
        }
    };
    // What the scenarios the reports name turn on is picked (#374).
    let picked = crate::record_scope::Scope::of_batch(
        repo,
        &GateCtx::from_repo(repo).ledger_root,
        project_id,
        &|id| read.names(id),
    );
    let mut gate_context = match load_gate_context_refreshed(repo, picked.as_ref()) {
        Ok(ctx) => ctx,
        Err(e) => {
            return crate::read_cause::repo_error(e).emit(operation, args.json);
        }
    };
    let mut indexed: Vec<&ScenarioId> = canon_gate::spec_coverage::latest_scenarios(&gate_context)
        .into_iter()
        .filter(|s| &s.project_id == project_id)
        .map(|s| &s.scenario_id)
        .collect();
    indexed.sort();
    let indexed: Vec<&str> = indexed.into_iter().map(ScenarioId::as_str).collect();
    let batch = match read.bind(&indexed) {
        Ok(batch) => batch,
        Err(error) => {
            return bind_refusal(&error).emit(operation, args.json);
        }
    };
    let scenario_ids: Vec<ScenarioId> = match batch
        .scenarios
        .iter()
        .map(|b| ScenarioId::parse(&b.scenario_id))
        .collect()
    {
        Ok(ids) => ids,
        Err(e) => {
            return crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", e.to_string())
                .hint(atip::Hint::text(
                    "`canon schema evidence.add` lists the accepted arguments and their forms",
                ))
                .emit(operation, args.json);
        }
    };
    let ci = ci_env.map(|env| env.into_run(batch.reports.clone()));
    for report in &batch.reports {
        crate::say!(
            args.json,
            "canon evidence add: {}: {} passed, {} failed, {} skipped",
            report.path,
            report.passed,
            report.failed,
            report.skipped
        );
    }

    if let Some(summary) = &args.summary {
        let subject = scenario_ids
            .iter()
            .map(ScenarioId::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let violations = scan_note_text(&subject, summary, args.command_result.as_deref());
        if !violations.is_empty() {
            return fabricated(&violations)
                .hint(atip::Hint::text("no record of the batch is written"))
                .emit(operation, args.json);
        }
    }

    // One flow-change index for the whole batch: each lookup is then a map
    // read, not a walk of every spec root per scenario (0.29 D3).
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    // 0.48: every scenario answers to its own briefs ([`crate::brief::attested_briefs`], [`crate::brief::hold_code`]). Unlike a single add, which also refuses on the 0.30-format briefs of every change governing the subject, the batch looks only at the briefs the scenario answers to.
    // A scenario a brief stops is skipped and reported; the rest are recorded. `--override-reason` waives the approval refusals, never a brief in the 0.30 format.
    let (held, carried): (Vec<Vec<BriefHold>>, Vec<Vec<Carried>>) = scenario_ids
        .iter()
        .map(|id| {
            let attested = crate::brief::attested_briefs(
                repo,
                &gate_context,
                &flow_changes,
                None,
                Some((project_id, id)),
            );
            let carried = carried_among(&gate_context, &attested);
            (holds_of(attested), carried)
        })
        .unzip();
    // Below `error`, and under advisory mode (0.62), a scenario an unanswered brief would skip is recorded.
    let mut tolerance = Tolerance::of(repo);
    let asked = args.override_reason.is_none() && held.iter().any(|holds| !holds.is_empty());
    let skips_held = match asked
        .then(|| tolerance.refuses(RuleId::BRIEF_UNAPPROVED))
        .transpose()
    {
        Ok(refuses) => refuses.unwrap_or(false),
        Err(error) => return error.emit(operation, args.json),
    };
    let (kept, held_back): (Vec<usize>, Vec<usize>) = (0..scenario_ids.len()).partition(|&i| {
        !held[i]
            .iter()
            .any(|hold| skips_held || hold.code == crate::old_briefs::CODE)
    });
    if kept.is_empty() {
        let all: Vec<(&ScenarioId, &[BriefHold])> = scenario_ids
            .iter()
            .zip(&held)
            .map(|(id, holds)| (id, holds.as_slice()))
            .collect();
        return all_held(&all).emit(operation, args.json);
    }
    let resolved_session = match crate::authors::resolve_optional_session(args.session_id.as_ref())
    {
        Ok(session) => session,
        Err(error) => return error.emit(operation, args.json),
    };
    let mut actor = Actor::new(args.actor_id.as_str(), args.role.clone());
    if let Some(session) = resolved_session {
        actor = session.attribute(actor);
    }
    // A scenario whose recorder looked at a fix that waits for its evidence is skipped like one a brief stops (0.68).
    crate::brief_findings::attach(&mut gate_context);
    let mut looked_at: Vec<(usize, Vec<String>)> = Vec::new();
    let kept: Vec<usize> = kept
        .into_iter()
        .filter(|&i| {
            let blockers = own_looks(&gate_context, project_id, &scenario_ids[i], &actor);
            let free = blockers.is_empty();
            if !free {
                looked_at.push((i, blockers));
            }
            free
        })
        .collect();
    if kept.is_empty() {
        let lines: Vec<String> = looked_at
            .iter()
            .map(|(i, blockers)| own_look_line(&scenario_ids[*i], blockers, &actor))
            .collect();
        return own_look_refusal(&lines).emit(operation, args.json);
    }
    let refusals: Vec<Vec<BriefRefusal>> = kept
        .iter()
        .map(|&i| {
            held[i]
                .iter()
                .map(|hold| BriefRefusal {
                    violation: unapproved(scenario_ids[i].as_str(), &hold.subject, &hold.brief),
                    changed: hold.code == crate::brief::CHANGED_CODE,
                })
                .collect()
        })
        .collect();
    say_override(args, &refusals.concat());
    if args.override_reason.is_none() {
        // Where the rule refuses, a kept scenario has no refusal.
        if let Err(error) = allow_briefs(&refusals.concat(), &mut tolerance) {
            return error.emit(operation, args.json);
        }
    }
    crate::brief::say_carried("canon evidence add", kept.iter().flat_map(|&i| &carried[i]));
    // A file only a skipped scenario binds is not stored.
    let mut batch = batch;
    if kept.len() < scenario_ids.len() {
        let mut kept_digests: std::collections::HashSet<_> = kept
            .iter()
            .flat_map(|&i| &batch.scenarios[i].attachments)
            .map(|attachment| attachment.sha256.clone())
            .collect();
        // A `--from-ci` record names every report of the batch in its `ci` block, so none of them may go unstored.
        if ci.is_some() {
            kept_digests.extend(batch.reports.iter().map(|report| report.sha256.clone()));
        }
        let dropped: std::collections::HashSet<_> = held_back
            .iter()
            .chain(looked_at.iter().map(|(i, _)| i))
            .flat_map(|&i| &batch.scenarios[i].attachments)
            .map(|attachment| attachment.sha256.clone())
            .filter(|digest| !kept_digests.contains(digest))
            .collect();
        batch.files.retain(|file| !dropped.contains(&file.sha256));
    }

    let ledger_root = gate_context.ctx.ledger_root.clone();
    // 0.58: one tag for every record of the batch, checked in every change the batch's scenarios belong to. A run of the
    // whole suite in CI was made in no step of one change, so it needs none (0.85.9). Only a server knows that CI calls: it
    // checked the job's identity, and in a checkout anybody can set the variables.
    let is_known_ci = ci.is_some() && crate::served::served();
    let tag = if is_known_ci && args.workflow.is_none() && args.step.is_none() {
        None
    } else {
        let flows = crate::brief_check::FlowChangesIndex::lazy();
        let mut changes: Vec<ChangeId> = Vec::new();
        for &i in &kept {
            for change in flows.changes_of(repo, project_id, &scenario_ids[i]) {
                if !changes.contains(change) {
                    changes.push(change.clone());
                }
            }
        }
        match crate::workflow::commands::check_tag(
            repo,
            args.workflow.as_deref(),
            args.step.as_deref(),
            &changes,
            &mut tolerance,
        ) {
            Ok(tag) => tag,
            Err(error) => return error.emit(operation, args.json),
        }
    };

    let at = Utc::now();
    warn_unmatched_surface_refs(repo, &args.surface_ref);
    let authority = crate::authority::for_policy(repo);
    let recorded: Vec<ScenarioId> = kept.iter().map(|&i| scenario_ids[i].clone()).collect();
    let steps = match steps_digests(repo, &args.commit, project_id) {
        Ok(steps) => steps,
        Err(error) => return error.emit(operation, args.json),
    };
    let records: Vec<EvidenceRecord> = kept
        .iter()
        .zip(&refusals)
        .map(|(&i, refusals)| {
            let binding = &batch.scenarios[i];
            let mut record = EvidenceRecord::new(
                Envelope::current(RecordKind::Evidence, at, actor.clone())
                    .with_authority(authority.clone()),
                None,
                Some(scenario_ids[i].clone()),
                args.run_id,
                binding.verdict,
            )
            .with_attachments(binding.attachments.clone())
            .with_project_id(project_id.clone())
            .with_evidence_sha(args.commit.sha.clone())
            .with_code(&args.commit.code_tree, args.commit.worktree_dirty)
            .with_steps_digest(steps.get(scenario_ids[i].as_str()).cloned());
            record = with_proof_of(record, args);
            if let Some(ci) = &ci {
                record = record.with_ci(ci.clone());
            }
            if let Some(brief_override) = brief_override_of(args, refusals) {
                record = record.with_brief_override(brief_override);
            }
            if !args.surface_ref.is_empty() {
                record = record.with_surface_ref(normalized_strings(&args.surface_ref));
            }
            if let Some((workflow, step)) = &tag {
                record = record.with_workflow_tag(workflow, step);
            }
            // The scenario's own briefs, and what the batch's one tag was let past.
            record.envelope.advisory = tolerance.mark_where(|passed| {
                passed.code.starts_with("WORKFLOW_")
                    || refusals.iter().any(|refusal| {
                        refusal.code() == passed.code && refusal.violation.subject == passed.subject
                    })
            });
            record.approval_carried = carried[i]
                .iter()
                .map(|carried| carried.note.clone())
                .collect();
            record
        })
        .collect();

    // A record that repeats its scenario's latest one is not written again
    // (`crate::retry`); the rest of the batch is.
    let all_bodies: Vec<serde_json::Value> = records
        .iter()
        .map(|record| record_body(record, args))
        .collect();
    let repeats: Vec<Option<crate::retry::Existing>> =
        repeats_of_latest(&ledger_root, picked.as_ref(), &all_bodies);
    let mut unchanged = Vec::new();
    for ((record, id), repeat) in records.iter().zip(&recorded).zip(&repeats) {
        if let Some(existing) = repeat {
            let eff = record.effective_verdict();
            crate::say!(
                args.json,
                "canon evidence add: unchanged — an identical record for {} (verdict {}) is already {}; nothing written",
                id.as_str(),
                verdict_slug(eff),
                existing.describe()
            );
            unchanged.push(EvidenceRecordEntry {
                landing: existing.landing(),
                subject: id.as_str().to_string(),
                outcome: format!("verdict {}", verdict_slug(eff)),
                next: None,
                unchanged: Some(true),
            });
        }
    }
    let (records, bodies, recorded): (
        Vec<EvidenceRecord>,
        Vec<serde_json::Value>,
        Vec<ScenarioId>,
    ) = unzip3(
        records
            .into_iter()
            .zip(all_bodies)
            .zip(recorded)
            .zip(&repeats)
            .filter(|(_, repeat)| repeat.is_none())
            .map(|(((record, body), id), _)| (record, body, id)),
    );
    let unnamed = unnamed_scenarios(&gate_context, repo, project_id, &scenario_ids);
    if records.is_empty() {
        let brief_skipped = say_held_back(&scenario_ids, &held, &held_back);
        let look_skipped = say_looked_at(&scenario_ids, looked_at, &actor);
        say_unnamed(args.json, project_id, &unnamed);
        if args.json {
            crate::json_out::mark_unchanged();
            crate::json_out::data(
                operation,
                &EvidenceAddReport {
                    records: unchanged,
                    skipped: Some(Vec::new()),
                    brief_skipped: Some(brief_skipped),
                    look_skipped: Some(look_skipped),
                    cases_without_scenario_id: Some(batch.without_id),
                    reports: Some(batch.reports),
                    unnamed: Some(unnamed),
                    stale_reviews: Vec::new(),
                    overrides: overrides_of(args, &refusals.concat()),
                },
            );
        }
        return 0;
    }
    let stale_reviews = stale_review_notices(&mut gate_context, &records);

    let bodies_len = bodies.len();
    let landed = match land_batch(
        repo,
        &committed(&ledger_root, picked.as_ref()),
        crate::evidence_attach::Attached {
            files: &batch.files,
            attachments,
        },
        bodies,
        promote,
        &mut |tier, records| {
            // Every refusal is behind us: the index refresh this writer owes happens with the first record, and none is owed
            // where the records could be picked.
            if picked.is_none() {
                crate::inventory::refresh_stale_index(repo, "canon evidence add");
            }
            tier.write_batch(records)
        },
    ) {
        Ok(landed) => landed,
        Err((error, None)) => return error.emit(operation, args.json),
        // `data.items` records how far promotion got; the report records were already staged.
        Err((error, Some(Stopped))) => {
            crate::incomplete::read_status(
                "read the repository status before completing evidence promotion",
            );
            return error.emit_with_data(
                operation,
                args.json,
                &Stopped::report(&error, bodies_len),
            );
        }
    };
    crate::record_scope::wrote(&ledger_root, RecordKind::Evidence);
    let json = args.json;
    tolerance.say("canon evidence add");
    crate::say!(
        json,
        "{}",
        crate::evidence_attach::stored_line("canon evidence add", batch.files.len(), landed.stored)
    );
    let mut written = Vec::new();
    for ((record, location), id) in records.iter().zip(&landed.locations).zip(&recorded) {
        let settled = match &location.promoted {
            Some(target) => crate::gate::StagedOutcome::Promoted {
                target: target.clone(),
            },
            None => crate::gate::StagedOutcome::Staged,
        };
        let eff = record.effective_verdict();
        crate::say!(
            json,
            "canon evidence add: {} for {} (verdict {}) — {}, then `canon gate check`",
            settled.landed(&location.staged),
            id.as_str(),
            verdict_slug(eff),
            settled.suffix()
        );
        written.push(EvidenceRecordEntry {
            landing: settled.landing(&location.staged),
            subject: id.as_str().to_string(),
            outcome: format!("verdict {}", verdict_slug(eff)),
            next: None,
            unchanged: None,
        });
    }
    written.extend(unchanged);
    let mut skipped = Vec::new();
    for (id, case) in &batch.unindexed {
        crate::say!(
            json,
            "canon evidence add: skipped {id} — not an indexed scenario of spec root `{}` (case `{case}`); index it (`canon inventory sync`) or fix the test name",
            project_id.as_str()
        );
        skipped.push(SkippedCase {
            scenario_id: id.clone(),
            case: case.clone(),
            reason: "not an indexed scenario",
        });
    }
    if batch.without_id > 0 {
        crate::say!(
            json,
            "canon evidence add: skipped {} case(s) that carry no scenario id",
            batch.without_id
        );
    }
    let brief_skipped = say_held_back(&scenario_ids, &held, &held_back);
    let look_skipped = say_looked_at(&scenario_ids, looked_at, &actor);
    say_unnamed(json, project_id, &unnamed);
    let stale = print_stale_reviews(&stale_reviews, promote, json);
    // The skipped scenarios are in the scope too: their subject's brief step is what the human `next:` should lead with.
    let scope = crate::next::Scope::Scenarios(
        scenario_ids
            .iter()
            .map(|id| id.as_str().to_string())
            .collect(),
    );
    crate::next::finish(
        repo,
        operation,
        &scope,
        !promote,
        json,
        &EvidenceAddReport {
            records: written,
            skipped: Some(skipped),
            brief_skipped: Some(brief_skipped),
            look_skipped: Some(look_skipped),
            cases_without_scenario_id: Some(batch.without_id),
            reports: Some(batch.reports),
            unnamed: Some(unnamed),
            stale_reviews: stale,
            overrides: overrides_of(args, &refusals.concat()),
        },
    );
    0
}

/// Unzips three-element tuples (std has `unzip` for pairs only).
fn unzip3<A, B, C>(rows: impl Iterator<Item = (A, B, C)>) -> (Vec<A>, Vec<B>, Vec<C>) {
    let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
    for (x, y, z) in rows {
        a.push(x);
        b.push(y);
        c.push(z);
    }
    (a, b, c)
}

/// Where one record of a batch landed: its staging location, and its
/// committed path when it was promoted.
#[derive(Clone, Debug, Serialize, JsonSchema)]
struct BatchLocation {
    staged: String,
    promoted: Option<String>,
}

/// What [`land_batch`] wrote.
struct LandedBatch {
    /// Blobs newly stored.
    stored: usize,
    locations: Vec<BatchLocation>,
}

/// Write a batch (0.18 D1, 0.36): first judge the promotion gate of every body (with `promote`), so a body the gate refuses
/// is refused before the first write: exit 2 with the gate's code for that record and `field` `/<index>`, nothing written
/// (`atip.codeexit.05`). Then check that the staging (and, with `promote`, the committed) evidence directory can be written,
/// store every bound file under the store lock, stage every body as one file through `write`, then promote that file. A failure
/// of the writing itself removes the file this call staged and every blob it newly stored (the lock is held
/// throughout, so no other writer's blob is touched), and is returned as the error. A gate refusal while the file is
/// promoted is not expected, since the gate was judged first; when it happens every record stays staged, and the stop
/// is `EVIDENCE_INCOMPLETE` (exit 1). `write` is the staging write, `GitTier::write_batch` outside tests.
/// Where a batch stopped after it had staged its file: nothing of it is promoted.
#[derive(Debug)]
struct Stopped;

/// What became of each report record when promotion stopped. These indices
/// are positions in the report-derived records, not pointers into `--input`.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct EvidencePromotionPartialReport {
    items: Vec<PromotionProgress>,
}

impl crate::reports::Report for EvidencePromotionPartialReport {
    // 1.2: the failed item's diagnostic now matches the ATIP/2 outer error.
    const SCHEMA_VERSION: &'static str = "1.2";
    const STATE_IN_DATA: bool = false;
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "lowercase")]
enum PromotionProgress {
    Failed {
        index: usize,
        #[schemars(schema_with = "crate::cli_error::error_schema")]
        error: serde_json::Value,
    },
    Skipped {
        index: usize,
    },
}

impl Stopped {
    fn report(error: &CliError, total: usize) -> EvidencePromotionPartialReport {
        let mut items = Vec::with_capacity(total);
        items.push(PromotionProgress::Failed {
            index: 0,
            error: serde_json::to_value(error.body()).expect("an error body serializes"),
        });
        items.extend((1..total).map(|index| PromotionProgress::Skipped { index }));
        EvidencePromotionPartialReport { items }
    }
}

/// The staging write of a batch: every body, in the order given, into one file.
type BatchWrite<'a> = dyn FnMut(
        &GitTier,
        &[&dyn StoredRecord],
    ) -> Result<Vec<canon_store::tier::WriteReceipt>, canon_store::tier::StoreError>
    + 'a;

/// [`land_batch_inner`], with the record that stopped promotion (`EVIDENCE_INCOMPLETE`, the only stop with an effect).
fn land_batch(
    repo: &Path,
    committed: &GitTier,
    attached: crate::evidence_attach::Attached<'_>,
    bodies: Vec<serde_json::Value>,
    promote: bool,
    write: &mut BatchWrite<'_>,
) -> Result<LandedBatch, (CliError, Option<Stopped>)> {
    let mut stopped = None;
    land_batch_inner(
        repo,
        committed,
        attached,
        bodies,
        promote,
        write,
        &mut stopped,
    )
    .map_err(|error| (error, stopped))
}

fn land_batch_inner(
    repo: &Path,
    committed: &GitTier,
    attached: crate::evidence_attach::Attached<'_>,
    bodies: Vec<serde_json::Value>,
    promote: bool,
    write: &mut BatchWrite<'_>,
    stopped: &mut Option<Stopped>,
) -> Result<LandedBatch, CliError> {
    let rolled_back = |code: (&'static str, Option<&'static str>), message: String| {
        with_reason(crate::cli_error::refused(code.0, message).hint(atip::Hint::text("no record of the batch is written: every record and blob this run staged, promoted or stored was removed")), code.1)
    };
    if promote {
        for (index, body) in bodies.iter().enumerate() {
            if let Err(refused) = canon_gate::promote::judge_evidence_body(body) {
                return Err(crate::cli_error::refused("PROMOTION_INVALID", format!("report record {} cannot be promoted: {}", index + 1, refused.violation.line()))
                    .hint(atip::Hint::text("fix the named record (its `actor.role` and its scenario or task) or run `canon evidence add-all` with `--no-promote`; nothing was written")));
            }
        }
    }
    crate::evidence_attach::require_store(repo, attached).map_err(|(file, e)| {
        rolled_back(
            crate::artifacts::evidence_store_code(&e),
            format!(
                "could not store {} in the artifact store: {e} ({})",
                file.resolved.display(),
                e.hint()
            ),
        )
    })?;
    let ledger_root = committed.root();
    let staging_root = evidence_staging_dir(ledger_root);
    let kind_dir = format!("kind={}", RecordKind::Evidence.as_str());
    let mut destinations = vec![staging_root.join(&kind_dir)];
    if promote {
        destinations.push(ledger_root.join(&kind_dir));
    }
    for dir in &destinations {
        let writable = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::metadata(dir))
            .map(|m| !m.permissions().readonly());
        let unwritable = |code: &'static str, message: String| {
            crate::cli_error::refused(code, message).hint(atip::Hint::text(crate::served::operators("make the evidence directory writable, then run the command again; nothing was written")))
        };
        match writable {
            Ok(true) => {}
            Ok(false) => {
                return Err(unwritable(
                    "WRITE_DENIED",
                    format!("{} is read-only", dir.display()),
                ));
            }
            Err(e) => {
                return Err(unwritable(
                    crate::read_cause::write_code_of_text(&e.to_string()),
                    format!("cannot prepare {}: {e}", dir.display()),
                ));
            }
        }
    }

    let held = crate::evidence_attach::store_files_held(repo, attached).map_err(|(file, e)| {
        rolled_back(
            crate::artifacts::evidence_store_code(&e),
            format!(
                "could not store {} in the artifact store: {e} ({})",
                file.resolved.display(),
                e.hint()
            ),
        )
    })?;
    let staging = GitTier::new(&staging_root);
    let count = bodies.len();
    let writes: Vec<RawWrite> = bodies
        .into_iter()
        .map(|body| RawWrite(RawRecord(body)))
        .collect();
    let writes: Vec<&dyn StoredRecord> = writes
        .iter()
        .map(|write| write as &dyn StoredRecord)
        .collect();
    let staged = match write(&staging, &writes) {
        Ok(receipts) => receipts.into_iter().next().map(|receipt| receipt.location),
        Err(e) => {
            held.rollback();
            return Err(rolled_back(
                ("WRITE_FAILED", None),
                format!("staging the {count} record(s) of the batch failed: {e}"),
            ));
        }
    };
    let mut promoted = None;
    if let Some(staged) = staged.as_deref().filter(|_| promote) {
        match crate::gate::try_promote_into(committed, ledger_root, staged) {
            Ok(target) => promoted = Some(target),
            Err(refusal) => {
                let why = if refusal.lines.trim().is_empty() {
                    refusal.error.message().to_string()
                } else {
                    refusal.lines.trim_end().to_string()
                };
                let error = format!(
                    "promoting the {count} record(s) of the batch ({staged}) was refused after the gate had passed them: {why}; they stay staged"
                );
                let _ = held.stored();
                *stopped = Some(Stopped);
                return Err(crate::cli_error::failed("EVIDENCE_INCOMPLETE", error).reason(refusal.error.code()).hint(atip::Hint::text("read what was done (`canon gate promote --dry-run`), then run `canon gate promote` to finish")));
            }
        }
    }
    let locations = staged.map_or_else(Vec::new, |staged| {
        vec![BatchLocation { staged, promoted }; count]
    });
    let stored = held.stored();
    Ok(LandedBatch { stored, locations })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence::tests::committed;
    use crate::evidence::tests::repo_with_plan_corpus;
    use crate::evidence::tests::staged_count;
    use canon_model::EvidenceVerdict;
    use canon_model::ProjectId;
    use canon_model::RoleId;

    /// The evidence files in staging, whether they read or not.
    fn staged_files(repo: &Path) -> usize {
        let root = evidence_staging_dir(&GateCtx::from_repo(repo).ledger_root);
        GitTier::new(root).evidence_paths().unwrap().len()
    }

    /// A scenario-keyed evidence body by `actor`, as a batch stages it.
    fn batch_body(scenario: &str, actor: Actor) -> serde_json::Value {
        let at = chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let record = EvidenceRecord::new(
            Envelope::current(RecordKind::Evidence, at, actor),
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("root").unwrap());
        serde_json::to_value(&record).unwrap()
    }

    /// evidence.add.115 and atip.codeexit.05: a batch that fails partway — its staging write fails after its blob is stored — leaves no committed
    /// record, no staged record and no new blob; a batch whose second record the promotion gate would refuse is refused before the first
    /// write (exit 2, `PROMOTION_INVALID`, no input field), so nothing at all is written.
    #[test]
    fn evidence_add_115_a_batch_that_fails_partway_leaves_nothing_behind() {
        let tmp = repo_with_plan_corpus();
        let repo = tmp.path();
        let ledger_root = GateCtx::from_repo(repo).ledger_root;
        std::fs::write(repo.join("junit.xml"), "<testsuite/>").unwrap();
        let files: Vec<crate::evidence_attach::BoundFile> =
            crate::evidence_attach::bind_artifacts(repo, &[repo.join("junit.xml")], 1024)
                .unwrap()
                .into_iter()
                .map(|(_, file)| file)
                .collect();
        let store = canon_gate::artifact_store::store_dir(repo);
        let blobs = || std::fs::read_dir(&store).map_or(0, std::iter::Iterator::count);
        let implementer = || Actor::new("impl", RoleId::parse("implementer").unwrap());
        let bodies = || {
            vec![
                batch_body("cart.add.01", implementer()),
                batch_body("cart.add.02", implementer()),
            ]
        };

        // The staging write fails: the disk is full.
        let mut failing = |_: &GitTier, _: &[&dyn StoredRecord]| {
            Err(canon_store::tier::StoreError::Io(std::io::Error::other(
                "disk full",
            )))
        };
        let Err((error, _)) = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies(),
            true,
            &mut failing,
        ) else {
            panic!("the write fails")
        };
        assert_eq!(
            (error.code(), error.exit()),
            ("WRITE_FAILED", 1),
            "{}",
            error.message()
        );
        assert_eq!(
            (staged_count(repo), committed(repo).len(), blobs()),
            (0, 0, 0),
            "nothing staged, committed or stored"
        );

        // The gate judges every record before the first write; the report-derived second record has no role.
        let refused = vec![
            batch_body("cart.add.01", implementer()),
            batch_body("cart.add.02", Actor::new_unattributed("legacy-writer")),
        ];
        let Err((error, _)) = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            refused,
            true,
            &mut |tier, records| tier.write_batch(records),
        ) else {
            panic!("the second record is refused")
        };
        assert_eq!(
            (error.code(), error.exit()),
            ("PROMOTION_INVALID", 2),
            "{}",
            error.message()
        );
        assert_eq!(error.field_pointer(), None);
        assert_eq!(
            (staged_count(repo), committed(repo).len(), blobs()),
            (0, 0, 0),
            "nothing was written, not even the first record"
        );

        // A read-only destination is refused before anything is written.
        let staging_kind = evidence_staging_dir(&ledger_root).join("kind=evidence");
        let original = std::fs::metadata(&staging_kind).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        std::fs::set_permissions(&staging_kind, readonly).unwrap();
        let outcome = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies(),
            true,
            &mut |tier, records| tier.write_batch(records),
        );
        std::fs::set_permissions(&staging_kind, original).unwrap();
        assert!(
            matches!(&outcome, Err((e, _)) if e.code() == "WRITE_DENIED" && e.exit() == 2),
            "{:?}",
            outcome.as_ref().err()
        );
        assert_eq!(blobs(), 0);

        let landed = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies(),
            true,
            &mut |tier, records| tier.write_batch(records),
        )
        .unwrap();
        assert_eq!(
            (
                landed.stored,
                landed.locations.len(),
                committed(repo).len(),
                blobs()
            ),
            (1, 2, 2, 1),
            "the same batch lands whole"
        );
        assert!(landed.locations.iter().all(|l| l.promoted.is_some()
            && l.promoted == landed.locations[0].promoted
            && l.staged == landed.locations[0].staged));
    }

    fn batch_fixture() -> (
        tempfile::TempDir,
        std::path::PathBuf,
        Vec<crate::evidence_attach::BoundFile>,
    ) {
        let tmp = repo_with_plan_corpus();
        let repo = tmp.path();
        let ledger_root = GateCtx::from_repo(repo).ledger_root;
        std::fs::write(repo.join("junit.xml"), "<testsuite/>").unwrap();
        let files = crate::evidence_attach::bind_artifacts(repo, &[repo.join("junit.xml")], 1024)
            .unwrap()
            .into_iter()
            .map(|(_, file)| file)
            .collect();
        (tmp, ledger_root, files)
    }

    /// atip.codeexit.05: a real batch run (`land_batch` over the real tiers) whose second record the gate refuses is refused before the first
    /// write: exit 2, `PROMOTION_INVALID`, no input field, and not one staged file, committed record or blob.
    #[test]
    fn atip_codeexit_05_a_batch_whose_second_record_the_gate_refuses_writes_nothing() {
        let (tmp, ledger_root, files) = batch_fixture();
        let repo = tmp.path();
        let before = (staged_count(repo), committed(repo).len());
        let implementer = || Actor::new("impl", RoleId::parse("implementer").unwrap());
        let mut writes = 0;
        let bodies = vec![
            batch_body("cart.add.01", implementer()),
            batch_body("cart.add.02", Actor::new_unattributed("legacy-writer")),
        ];
        let Err((error, stopped)) = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies,
            true,
            &mut |tier, records| {
                writes += 1;
                tier.write_batch(records)
            },
        ) else {
            panic!("the second record is refused")
        };
        assert_eq!(
            (error.code(), error.exit(), error.field_pointer()),
            ("PROMOTION_INVALID", 2, None),
            "{}",
            error.message()
        );
        assert!(
            error.message().contains("report record 2") && error.message().contains("cart.add.02"),
            "{}",
            error.message()
        );
        assert!(
            stopped.is_none(),
            "a refusal before the first write has no place it stopped at"
        );
        assert_eq!(writes, 0, "the write closure was never called");
        assert_eq!((staged_count(repo), committed(repo).len()), before);
        assert!(
            !canon_gate::artifact_store::store_dir(repo).exists()
                || std::fs::read_dir(canon_gate::artifact_store::store_dir(repo))
                    .unwrap()
                    .next()
                    .is_none(),
            "no blob was stored"
        );
    }

    /// A report-derived record the gate passed but refuses while promoting yields `EVIDENCE_INCOMPLETE`, not an input batch error.
    #[test]
    fn atip_codeexit_05_a_refusal_found_while_promoting_is_evidence_incomplete_without_an_input_pointer()
     {
        let (tmp, ledger_root, files) = batch_fixture();
        let repo = tmp.path();
        let implementer = || Actor::new("impl", RoleId::parse("implementer").unwrap());
        let bodies = vec![
            batch_body("cart.add.01", implementer()),
            batch_body("cart.add.02", implementer()),
            batch_body("cart.add.03", implementer()),
        ];
        let staging = evidence_staging_dir(&ledger_root);
        // The staged file is damaged after it was written, which the gate's earlier judgement of the bodies could not see.
        let Err((error, stopped)) = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies,
            true,
            &mut |tier, records| {
                let receipts = tier.write_batch(records)?;
                let file = staging.join(&receipts[0].location);
                let text = std::fs::read_to_string(&file).unwrap();
                std::fs::write(&file, text.replacen("cart.add.02", "cart.add.04", 1)).unwrap();
                Ok(receipts)
            },
        ) else {
            panic!("the file is refused when promoted")
        };
        assert_eq!(
            (error.code(), error.exit(), error.field_pointer()),
            ("EVIDENCE_INCOMPLETE", 1, None),
            "{}",
            error.message()
        );
        assert_eq!(error.reason_name(), Some("PROMOTION_INVALID"));
        assert!(stopped.is_some(), "the batch wrote before it stopped");
        assert_eq!(
            (committed(repo).len(), staged_files(repo)),
            (0, 1),
            "nothing is promoted, and the one staged file stays"
        );
        let answer = crate::json_out::failure_value(
            "canon evidence add-all",
            &error,
            Some(&Stopped::report(&error, 3)),
        );
        assert_eq!(answer["meta"]["output"], "EvidencePromotionPartialReport");
        assert_eq!(answer["meta"]["schemaVersion"], "1.2");
        let items = &answer["data"]["items"];
        assert_eq!(items[0]["error"], answer["error"]);
        let of = |i: usize| (items[i]["index"].clone(), items[i]["status"].clone());
        assert_eq!(
            [of(0), of(1), of(2)],
            [
                (0.into(), "failed".into()),
                (1.into(), "skipped".into()),
                (2.into(), "skipped".into())
            ]
        );
    }
}
