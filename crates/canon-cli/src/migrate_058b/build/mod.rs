//! Builds the deterministic 0.58b plan stage by stage; then the `.gitignore` entry, the plan digest and the
//! preservation events.

mod approvals;
mod progress_rows;
mod records;
mod references;
mod strategies;

use canon_model::QuotedFrom;
use canon_model::RoleId;
use canon_model::envelope::Actor;
use canon_model::envelope::Envelope;
use canon_model::envelope::RecordKind;
use canon_model::paths;
use canon_model::records::MigrationEventSummary;
use canon_model::records::PreservationEvent;
use canon_model::records::PreservationEventType;
use canon_model::records::PreservationObject;
use canon_model::records::PreservationOutcome;
use canon_store::partition::resolve_name;
use chrono::Utc;
use serde_json::Value;
use sha2::Digest as _;
use sha2::Sha256;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use self::approvals::chain_change_states;
use self::approvals::fold_approval_lines;
use self::progress_rows::upgrade_progress_rows;
use self::records::upgrade_records;
use self::references::close_references;
use self::references::verify_references;
use self::strategies::retire_strategy_files;
use crate::cli_error::CliError;
use crate::cli_error::refused;
use crate::migrate::RelayArgs;
use crate::migrate_058b::digests::deterministic_ulid_from_seed;
use crate::migrate_058b::digests::pretty_json_bytes;
use crate::migrate_058b::digests::seal_value_digest;
use crate::migrate_058b::digests::sha256_prefixed;
use crate::migrate_058b::files::rel_slash;
use crate::migrate_058b::format_marker::read_format_marker;
use crate::migrate_058b::git_state::ignored_record_paths;
use crate::migrate_058b::plan::EffectiveApprovalState;
use crate::migrate_058b::plan::Plan058b;
use crate::migrate_058b::plan::PlannedWrite;
use crate::migrate_058b::rewrite::final_rel;
use crate::migrate_layout;
use crate::safety::Effect;

/// The two record tiers the plan reads.
pub(crate) struct Roots {
    pub(crate) ledger: PathBuf,
    pub(crate) archive: Option<PathBuf>,
}

/// What the stages of one plan collect.
#[derive(Default)]
pub(crate) struct Draft {
    pub(crate) writes_map: BTreeMap<String, Vec<u8>>,
    pub(crate) removals_set: BTreeSet<String>,
    pub(crate) input_sha256s: Vec<String>,
    pub(crate) history_copies: Vec<(String, String)>,
    pub(crate) unavailable_retirement_digests: Vec<String>,
    pub(crate) unmatched_relay_entries: Vec<String>,
    pub(crate) local_only_retired_count: usize,
    // Track `old_rel_path -> (new_rel_path, new_digest)`,
    // `(old_key, old_digest8) -> (new_key, new_digest)` (disambiguating multi-version records),
    // AND `old_digest -> new_digest`.
    pub(crate) path_map: BTreeMap<String, (String, String)>,
    pub(crate) key_map: BTreeMap<(String, String), (String, String)>,
    pub(crate) digest_map: BTreeMap<String, String>,
    // All candidate record JSON values indexed by their current (or planned) relative path
    pub(crate) planned_records: BTreeMap<String, (RecordKind, Value, String)>,
    pub(crate) fixity_checked_objects: Vec<PreservationObject>,
    // The record files this run upgrades and the approval records it folds, for the migration event's counts.
    pub(crate) upgraded_rels: Vec<String>,
    pub(crate) ssh_retirements: usize,
    pub(crate) folded_rels: Vec<String>,
    pub(crate) relay_files_removed: usize,
    pub(crate) pre_approval_states: BTreeMap<String, EffectiveApprovalState>,
    // What the run names and leaves as it is: no plan by itself.
    pub(crate) kept: Vec<Effect>,
}

/// Build the complete deterministic 0.58b migration plan without mutating disk.
pub fn build_plan(repo: &Path, relay_args: &RelayArgs) -> Result<Plan058b, CliError> {
    let ledger = canon_gate::GateCtx::from_repo(repo).ledger_root;
    let archive = canon_store::archive::archive_root_of(&ledger);
    let roots = Roots { ledger, archive };
    let mut draft = Draft::default();

    upgrade_records(repo, &roots, &mut draft)?;
    let record_upgrades = draft.upgraded_rels.len();
    retire_strategy_files(repo, &mut draft)?;
    let chained_changes = fold_approval_lines(repo, &roots.ledger, &mut draft)?;
    let brief_approvals_folded = draft.folded_rels.len();
    chain_change_states(repo, &roots.ledger, &chained_changes, &mut draft)?;
    let references_rewritten = close_references(repo, &roots, &mut draft)?;
    verify_references(&draft.planned_records)?;

    let Draft {
        mut writes_map,
        mut removals_set,
        mut input_sha256s,
        history_copies,
        mut unavailable_retirement_digests,
        mut unmatched_relay_entries,
        local_only_retired_count,
        path_map,
        planned_records,
        fixity_checked_objects,
        upgraded_rels,
        ssh_retirements,
        folded_rels,
        relay_files_removed,
        pre_approval_states,
        kept,
        ..
    } = draft;
    let ledger = roots.ledger;
    let mut summary_effects: Vec<Effect> = kept;

    // Materialize all modified/new records into `writes_map`. What this loop writes is what the run leaves on disk,
    // so it is also where the migration event's output list comes from: each record written, at its final digest.
    let mut written_records: Vec<(&str, &str)> = Vec::new();
    for (rel, (_kind, val, dig)) in &planned_records {
        let on_disk = repo.join(rel);
        let bytes = pretty_json_bytes(val)?;
        let unchanged =
            on_disk.is_file() && fs::read(&on_disk).ok().as_deref() == Some(bytes.as_slice());
        if !unchanged {
            writes_map.insert(rel.clone(), bytes);
            removals_set.remove(rel);
            written_records.push((rel, dig));
        }
    }

    let (sqlite_rekeys, sqlite_before_rows, sqlite_after_rows) = upgrade_progress_rows(repo)?;
    let sqlite_upgrades = sqlite_rekeys.len();

    // ------------------------------------------------------------------------
    // Step 6: `.gitignore` entry for `.canon/migrate/` (+ preservation_event allowlist) & `.canon/format`
    // ------------------------------------------------------------------------
    let gitignore_path = repo.join(".gitignore");
    let gitignore_existing = canon_store::eio::read_to_string(&gitignore_path).unwrap_or_default();
    let needs_migrate_ignore = !gitignore_existing
        .lines()
        .any(|l| l.trim() == paths::MIGRATE_GITIGNORE);
    let ignores_ledger_star = gitignore_existing
        .lines()
        .any(|l| l.trim() == ".canon/ledger/*");
    let needs_preservation_reinclude = ignores_ledger_star
        && !gitignore_existing
            .lines()
            .any(|l| l.trim() == "!.canon/ledger/kind=preservation_event/");
    let gitignore_needed = needs_migrate_ignore || needs_preservation_reinclude;
    if gitignore_needed {
        let mut updated = gitignore_existing;
        if needs_preservation_reinclude {
            if updated.contains("!.canon/ledger/kind=change_state/\n") {
                updated = updated.replacen(
                    "!.canon/ledger/kind=change_state/\n",
                    "!.canon/ledger/kind=change_state/\n!.canon/ledger/kind=preservation_event/\n",
                    1,
                );
            } else {
                if !updated.is_empty() && !updated.ends_with('\n') {
                    updated.push('\n');
                }
                updated.push_str("!.canon/ledger/kind=preservation_event/\n");
            }
        }
        if needs_migrate_ignore {
            if !updated.is_empty() && !updated.ends_with('\n') {
                updated.push('\n');
            }
            updated.push_str("# canon's crash-safe migration journal and pre-migration backups -- local, never committed.\n");
            updated.push_str(paths::MIGRATE_GITIGNORE);
            updated.push('\n');
        }
        writes_map.insert(".gitignore".to_string(), updated.into_bytes());
    }

    let format_marker_needed =
        !migrate_layout::records_are_current(read_format_marker(repo).as_deref());

    let has_data_changes = record_upgrades > 0
        || brief_approvals_folded > 0
        || ssh_retirements > 0
        || sqlite_upgrades > 0
        || relay_files_removed > 0
        || references_rewritten > 0;

    let needs_work = has_data_changes || format_marker_needed || gitignore_needed;

    // ------------------------------------------------------------------------
    // Step 7: Compute the deterministic plan_digest BEFORE building the preservation events (their time is not hashed)
    // ------------------------------------------------------------------------
    let mut hasher = Sha256::new();
    hasher.update(b"canon-migrate-0.58b-v1\n");
    for (rel, bytes) in &writes_map {
        hasher.update(b"W:");
        hasher.update(rel.as_bytes());
        hasher.update(b":");
        hasher.update(sha256_prefixed(bytes).as_bytes());
        hasher.update(b"\n");
    }
    for rel in &removals_set {
        hasher.update(b"R:");
        hasher.update(rel.as_bytes());
        hasher.update(b"\n");
    }
    for r in &sqlite_after_rows {
        hasher.update(b"S:");
        hasher.update(r.kind.as_bytes());
        hasher.update(b":");
        hasher.update(r.id.as_bytes());
        hasher.update(b":");
        hasher.update(r.body_sha256.as_bytes());
        hasher.update(b"\n");
    }
    let plan_digest = format!("sha256:{}", canon_model::hex_lower(hasher.finalize()));

    // Emit the two `preservation_event` records (`fixity check` + `migration`) when migrating. Their `at` is the time of
    // this run (0.60.1 #316): a commit writes the events its own run built, and a resumed run writes the persisted bytes.
    if has_data_changes || format_marker_needed {
        let at = Utc::now();
        let fixity_op_id = deterministic_ulid_from_seed(&format!("fixity:{plan_digest}"));
        let migration_op_id = deterministic_ulid_from_seed(&format!("migration:{plan_digest}"));

        // The migration event lists and counts only what git keeps: an ignored file is migrated and left out.
        let ignored = ignored_record_paths(
            repo,
            written_records
                .iter()
                .map(|(rel, _)| *rel)
                .chain(history_copies.iter().map(|(rel, _)| rel.as_str())),
        )?;
        let kept = |rel: &str| !ignored.contains(final_rel(&path_map, rel));

        // Event 1: fixity check
        let fixity_actor = match RoleId::parse("system") {
            Ok(r) => Actor::new("canon-migrate", r),
            Err(_) => Actor::new_unattributed("canon-migrate"),
        };
        let mut fixity_env = Envelope::current(RecordKind::PreservationEvent, at, fixity_actor);
        fixity_env.authority = Some("decision:direct".to_string());
        let mut fixity_event = PreservationEvent::new(
            fixity_env,
            PreservationEventType::FixityCheck,
            PreservationOutcome::Success,
            format!(
                "pre-migration fixity check passed across {} record file(s)",
                fixity_checked_objects.len()
            ),
            fixity_checked_objects,
            fixity_op_id,
        );
        fixity_event.idempotency_key = Some(format!("fixity:{plan_digest}"));
        let mut fixity_val = serde_json::to_value(&fixity_event).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot encode fixity event: {e}"),
            )
        })?;
        let _ = seal_value_digest(&mut fixity_val)?;
        let fixity_tier_rel = resolve_name(RecordKind::PreservationEvent, &fixity_val)
            .map_err(|e| {
                refused(
                    "MIGRATION_INVALID",
                    format!("cannot name fixity event: {e}"),
                )
            })?
            .relative_path(RecordKind::PreservationEvent.as_str(), "json");
        writes_map.insert(
            rel_slash(repo, &ledger.join(&fixity_tier_rel)),
            pretty_json_bytes(&fixity_val)?,
        );

        // Event 2: migration
        let mig_actor_id = relay_args.actor.as_deref().unwrap_or("canon-migrate");
        let mig_actor = match RoleId::parse("operator") {
            Ok(r) => Actor::new(mig_actor_id, r),
            Err(_) => Actor::new_unattributed(mig_actor_id),
        };
        let mut mig_env = Envelope::current(RecordKind::PreservationEvent, at, mig_actor);
        mig_env.authority = Some(match relay_args.via.as_deref() {
            Some(_) => {
                crate::authority::for_decision(relay_args.relay_ref.as_deref().map(str::trim))
            }
            None => crate::authority::for_decision(None),
        });
        let mut mig_event = PreservationEvent::new(
            mig_env,
            PreservationEventType::Migration,
            PreservationOutcome::Success,
            format!(
                "migrated repository to format {}: {} record(s), {} brief approval(s), {} SSH retirement(s), {} SQLite row(s)",
                migrate_layout::RECORDS_058,
                upgraded_rels.iter().filter(|rel| kept(rel)).count(),
                folded_rels.iter().filter(|rel| kept(rel)).count(),
                ssh_retirements,
                sqlite_upgrades
            ),
            Vec::new(),
            migration_op_id,
        );
        mig_event.idempotency_key = Some(format!("migration:{plan_digest}"));
        if let (Some(via), Some(rref), Some(note), Some(approver)) = (
            relay_args.via.as_deref(),
            relay_args.relay_ref.as_deref(),
            relay_args.note.as_deref(),
            relay_args.approver.as_deref(),
        ) {
            mig_event.on_behalf_of = Some(approver.to_string());
            mig_event.quoted_from = Some(QuotedFrom {
                source: rref.to_string(),
                via: via.to_string(),
                exact: note.to_string(),
                prefix: None,
                suffix: None,
            });
        }
        input_sha256s.sort();
        let output_digests = written_records
            .iter()
            .filter(|(rel, _)| !ignored.contains(*rel))
            .map(|(rel, dig)| format!("{rel}={dig}"))
            .collect();
        let mut history_copies: Vec<String> = history_copies
            .into_iter()
            .filter(|(rel, _)| !ignored.contains(rel))
            .map(|(rel, raw_sha)| format!("{rel} ({raw_sha})"))
            .collect();
        history_copies.sort();
        unavailable_retirement_digests.sort();
        unmatched_relay_entries.sort();
        mig_event.migration_summary = Some(MigrationEventSummary {
            input_sha256s,
            output_digests,
            history_copies,
            unavailable_retirement_digests,
            unmatched_relay_entries,
            local_only_retired_count,
        });
        let mut mig_val = serde_json::to_value(&mig_event).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot encode migration event: {e}"),
            )
        })?;
        let _ = seal_value_digest(&mut mig_val)?;
        let mig_tier_rel = resolve_name(RecordKind::PreservationEvent, &mig_val)
            .map_err(|e| {
                refused(
                    "MIGRATION_INVALID",
                    format!("cannot name migration event: {e}"),
                )
            })?
            .relative_path(RecordKind::PreservationEvent.as_str(), "json");
        writes_map.insert(
            rel_slash(repo, &ledger.join(&mig_tier_rel)),
            pretty_json_bytes(&mig_val)?,
        );
    }

    // `.canon/format` is written LAST!
    if format_marker_needed {
        writes_map.insert(
            paths::FORMAT_FILE.to_string(),
            format!("{}\n", migrate_layout::RECORDS_058).into_bytes(),
        );
    }

    // Build ordered writes: everything except `.canon/format` first, `.canon/format` strictly last.
    let mut writes: Vec<PlannedWrite> = writes_map
        .iter()
        .filter(|(k, _)| k.as_str() != paths::FORMAT_FILE)
        .map(|(k, v)| PlannedWrite {
            rel_path: k.clone(),
            bytes: v.clone(),
        })
        .collect();
    if let Some(fmt_bytes) = writes_map.get(paths::FORMAT_FILE) {
        writes.push(PlannedWrite {
            rel_path: paths::FORMAT_FILE.to_string(),
            bytes: fmt_bytes.clone(),
        });
    }
    // Only include paths in `plan.removals` that actually existed on disk before migration and
    // are not also being written (never synthetic intermediate paths from multi-step rewrites).
    let removals: Vec<String> = removals_set
        .into_iter()
        .filter(|r| !writes_map.contains_key(r) && repo.join(r).exists())
        .collect();

    for w in &writes {
        summary_effects.push(Effect::path("write", w.rel_path.clone()));
    }
    for r in &removals {
        summary_effects.push(Effect::path("delete", r.clone()));
    }
    if sqlite_upgrades > 0 {
        summary_effects.push(
            Effect::record("rewrite", format!("sqlite:{}", paths::PROGRESS_DB_FILE)).detail(
                format!("{sqlite_upgrades} legacy progress row(s) upgraded to 0.58b"),
            ),
        );
    }

    Ok(Plan058b {
        plan_digest,
        needs_work,
        record_upgrades,
        brief_approvals_folded,
        ssh_retirements,
        sqlite_upgrades,
        relay_files_removed,
        references_rewritten,
        format_marker_needed,
        gitignore_needed,
        writes,
        removals,
        sqlite_rekeys,
        sqlite_before_rows,
        sqlite_after_rows,
        pre_approval_states,
        summary_effects,
        layout: None,
    })
}
