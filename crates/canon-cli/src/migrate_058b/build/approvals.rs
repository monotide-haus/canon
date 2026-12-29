//! Stage 3: folding legacy approvals into `change_state` chains, and chaining the rest.

use canon_model::envelope::RecordKind;
use canon_model::paths;
use canon_model::records::ChangeDecision;
use canon_model::records::ChangeState;
use canon_model::ChangeId;
use canon_store::partition::resolve_name;
use serde::Deserialize as _;
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::Draft;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::migrate_058b::approval_state::compute_pre_migration_approval_state;
use crate::migrate_058b::approval_state::legacy_approval_line;
use crate::migrate_058b::approved_lines::collect_approved_lines;
use crate::migrate_058b::approved_lines::decision_tie_rank;
use crate::migrate_058b::approved_lines::parse_legacy_approved_line;
use crate::migrate_058b::digests::seal_value_digest;
use crate::migrate_058b::files::rel_slash;

/// What [`fold_approval_lines`] chained, and the lines it left for [`follow_newer_lines`].
pub(crate) struct Folded {
    pub(crate) chained: BTreeSet<ChangeId>,
    /// The approval of a line that is newer than every record of a change folded before: a canon of before the fold wrote
    /// it on a branch that held no record.
    pub(crate) newer: Vec<ChangeState>,
}

/// Folds the `Approved:` lines and `approval-relay.json` of every change into its `change_state` chain.
pub(crate) fn fold_approval_lines(
    repo: &Path,
    ledger: &Path,
    draft: &mut Draft,
) -> Result<Folded, CliError> {
    let Draft {
        removals_set,
        unmatched_relay_entries,
        path_map,
        planned_records,
        folded_rels,
        relay_files_removed,
        pre_approval_states,
        ..
    } = draft;

    // ------------------------------------------------------------------------
    // Step 3: Fold legacy `Approved:` lines & `approval-relay.json` into `change_state` chain
    // ------------------------------------------------------------------------
    let mut chained_changes: BTreeSet<ChangeId> = BTreeSet::new();
    let mut newer = Vec::new();
    let changes_dir = repo.join(paths::CHANGES_DIR);
    if changes_dir.is_dir() {
        let mut change_dirs: Vec<PathBuf> = fs::read_dir(&changes_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        change_dirs.sort();

        for change_dir in change_dirs {
            let Some(slug) = change_dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let brief_path = change_dir.join("brief.md");
            let relay_path = crate::approval_relay::path(&brief_path);

            // Validate `approval-relay.json` if present
            let relay_entries = if relay_path.is_file() {
                match crate::approval_relay::read(&brief_path) {
                    Ok(entries) => {
                        let rel = rel_slash(repo, &relay_path);
                        removals_set.insert(rel);
                        *relay_files_removed += 1;
                        entries
                    }
                    Err(e) => {
                        return Err(refused(
                            "MIGRATION_INVALID",
                            format!("malformed approval-relay.json: {e}"),
                        )
                        .reason("RECORD_MALFORMED"));
                    }
                }
            } else {
                Vec::new()
            };

            if !brief_path.is_file() {
                continue;
            }
            let brief_text = canon_store::eio::read_to_string(&brief_path).map_err(|e| {
                refused(
                    "MIGRATION_INVALID",
                    format!("cannot read `{}`: {e}", brief_path.display()),
                )
            })?;

            // Capture pre-migration effective approval state (F2 equivalence check!)
            let pre_state = compute_pre_migration_approval_state(repo, slug, &brief_text);
            pre_approval_states.insert(slug.to_string(), pre_state);

            let lines = collect_approved_lines(&brief_text);
            if lines.is_empty() {
                continue;
            }
            let Ok(change_id) = ChangeId::parse(slug) else {
                continue;
            };

            // Collect existing `change_state` records for this change from planned_records
            let mut existing_for_change: Vec<(String, ChangeState)> = Vec::new();
            for (rpath, (kind, val, _)) in &*planned_records {
                if *kind == RecordKind::ChangeState {
                    if let Ok(cs) = serde_json::from_value::<ChangeState>(val.clone()) {
                        if cs.change_id == change_id {
                            existing_for_change.push((rpath.clone(), cs));
                        }
                    }
                }
            }

            // Skip folding if this change ALREADY has a schema>=3 `approved` record matching the selected line
            let already_folded = existing_for_change.iter().any(|(_, cs)| {
                cs.state == ChangeDecision::Approved
                    && cs.envelope.schema >= RecordKind::ChangeState.schema_version()
            });
            if already_folded {
                let newest = existing_for_change
                    .iter()
                    .map(|(_, cs)| cs.envelope.at)
                    .max();
                if let Some(line) = legacy_approval_line(&brief_text)
                    .filter(|line| crate::brief::approved_at(line) > newest)
                {
                    newer.push(parse_legacy_approved_line(
                        &change_id,
                        line,
                        &relay_entries,
                        &mut BTreeSet::new(),
                    )?);
                }
                continue;
            }

            let selected_line = legacy_approval_line(&brief_text).map(str::to_string);
            let mut matched_relay_indices: BTreeSet<usize> = BTreeSet::new();

            // Partition into historical lines (file order) and selected line
            let mut historical_states: Vec<ChangeState> = Vec::new();
            let mut selected_state: Option<ChangeState> = None;

            for line in &lines {
                let parsed = parse_legacy_approved_line(
                    &change_id,
                    line,
                    &relay_entries,
                    &mut matched_relay_indices,
                )?;
                let is_selected =
                    selected_line.as_deref() == Some(line.as_str()) && selected_state.is_none();
                if is_selected {
                    selected_state = Some(parsed);
                } else {
                    historical_states.push(parsed);
                }
            }

            for (idx, entry) in relay_entries.iter().enumerate() {
                if !matched_relay_indices.contains(&idx) {
                    unmatched_relay_entries.push(format!(
                        "{slug}:{} ({})",
                        entry.digest(),
                        entry.reference()
                    ));
                }
            }

            // Build deterministic linear chain:
            //   1. historical Approved lines (in file order, strictly BEFORE selected)
            //   2. selected Approved line + existing deferred/dropped/reopened records sorted by
            //      `(at, kind_tie_rank)` where Approved < Reopened < Deferred < Dropped at equal `at`
            let mut tail_events: Vec<(Option<String>, ChangeState)> = Vec::new();
            if let Some(sel) = selected_state {
                tail_events.push((None, sel));
            }
            for (old_rel, cs) in existing_for_change {
                tail_events.push((Some(old_rel), cs));
            }
            tail_events.sort_by(|(_, a), (_, b)| {
                a.envelope
                    .at
                    .cmp(&b.envelope.at)
                    .then_with(|| decision_tie_rank(a.state).cmp(&decision_tie_rank(b.state)))
            });

            let mut chain: Vec<(Option<String>, ChangeState)> =
                historical_states.into_iter().map(|cs| (None, cs)).collect();
            chain.extend(tail_events);

            // Seal chain sequentially so each `supersedes` points to previous record's JCS digest
            let mut prev_digest: Option<String> = None;
            for (old_rel, mut cs) in chain {
                cs.supersedes.clone_from(&prev_digest);
                let (new_rel, val, dig) = sealed(repo, ledger, &mut cs)?;
                if let Some(old_path) = old_rel {
                    if old_path != new_rel {
                        removals_set.insert(old_path.clone());
                        planned_records.remove(&old_path);
                    }
                    path_map.insert(old_path, (new_rel.clone(), dig.clone()));
                } else {
                    folded_rels.push(new_rel.clone());
                }
                planned_records.insert(new_rel, (RecordKind::ChangeState, val, dig.clone()));
                prev_digest = Some(dig);
            }
            chained_changes.insert(change_id);
        }
    }

    Ok(Folded {
        chained: chained_changes,
        newer,
    })
}

/// Chains the `change_state` records of every change [`fold_approval_lines`] did not.
pub(crate) fn chain_change_states(
    repo: &Path,
    ledger: &Path,
    chained_changes: &BTreeSet<ChangeId>,
    draft: &mut Draft,
) -> Result<(), CliError> {
    let Draft {
        removals_set,
        path_map,
        digest_map,
        planned_records,
        ..
    } = draft;

    // Step 3b: Chain `supersedes` for every change that has `change_state` records (e.g. deferred/
    // dropped/reopened or moved from `.canon/archive/kind=change_state/`) even without `Approved:`
    // lines or a `brief.md`, so 0.58b never leaves disconnected roots (`change-state-fork`).
    let mut unchained_by_change: BTreeMap<ChangeId, Vec<(String, ChangeState)>> = BTreeMap::new();
    for (rpath, (kind, val, _)) in &*planned_records {
        if *kind == RecordKind::ChangeState {
            if let Ok(cs) = serde_json::from_value::<ChangeState>(val.clone()) {
                if !chained_changes.contains(&cs.change_id) {
                    unchained_by_change
                        .entry(cs.change_id.clone())
                        .or_default()
                        .push((rpath.clone(), cs));
                }
            }
        }
    }
    for (change_id, mut group) in unchained_by_change {
        let refs: Vec<&ChangeState> = group.iter().map(|(_, cs)| cs).collect();
        if canon_gate::set_aside::resolve_chain_head(&change_id, &refs).is_ok() {
            continue;
        }
        // Preserve existing `supersedes` topological depth (resolving pre-Step-1 digests through
        // `digest_map`) so equal-timestamp 0.58a chains (e.g. Deferred -> Reopened) never invert.
        let mut parent_by_dig: BTreeMap<String, Option<String>> = BTreeMap::new();
        for (_, cs) in &group {
            if let Some(ref d) = cs.envelope.digest {
                let sup = cs
                    .supersedes
                    .as_ref()
                    .map(|s| digest_map.get(s).cloned().unwrap_or_else(|| s.clone()));
                parent_by_dig.insert(d.clone(), sup);
            }
        }
        let depth_of = |cs: &ChangeState| -> usize {
            let mut depth = 0usize;
            let mut cur = cs
                .supersedes
                .as_ref()
                .map(|s| digest_map.get(s).cloned().unwrap_or_else(|| s.clone()));
            let mut seen = BTreeSet::new();
            while let Some(d) = cur {
                if !seen.insert(d.clone()) || !parent_by_dig.contains_key(&d) {
                    break;
                }
                depth += 1;
                cur = parent_by_dig.get(&d).and_then(Clone::clone);
            }
            depth
        };
        group.sort_by(|(pa, a), (pb, b)| {
            a.envelope
                .at
                .cmp(&b.envelope.at)
                .then_with(|| depth_of(a).cmp(&depth_of(b)))
                .then_with(|| decision_tie_rank(a.state).cmp(&decision_tie_rank(b.state)))
                .then_with(|| pa.cmp(pb))
        });
        let mut prev_digest: Option<String> = None;
        for (old_path, mut cs) in group {
            let old_dig = cs.envelope.digest.clone();
            cs.supersedes.clone_from(&prev_digest);
            let (new_rel, val, dig) = sealed(repo, ledger, &mut cs)?;
            if old_path != new_rel {
                removals_set.insert(old_path.clone());
                planned_records.remove(&old_path);
            }
            path_map.insert(old_path, (new_rel.clone(), dig.clone()));
            if let Some(od) = old_dig {
                digest_map.insert(od, dig.clone());
            }
            planned_records.insert(new_rel, (RecordKind::ChangeState, val, dig.clone()));
            prev_digest = Some(dig);
        }
    }

    Ok(())
}

/// Writes each of `newer` after the head of its change's chain, which [`chain_change_states`] has made one.
pub(crate) fn follow_newer_lines(
    repo: &Path,
    ledger: &Path,
    newer: Vec<ChangeState>,
    draft: &mut Draft,
) -> Result<(), CliError> {
    for mut cs in newer {
        let chain: Vec<ChangeState> = draft
            .planned_records
            .values()
            .filter(|(kind, ..)| *kind == RecordKind::ChangeState)
            .filter_map(|(_, val, _)| ChangeState::deserialize(val).ok())
            .filter(|state| state.change_id == cs.change_id)
            .collect();
        let refs: Vec<&ChangeState> = chain.iter().collect();
        let head = canon_gate::set_aside::resolve_chain_head(&cs.change_id, &refs)
            .map_err(|violation| refused("MIGRATION_INVALID", violation.detail))?;
        cs.supersedes = head.and_then(|head| head.envelope.digest.clone());
        let (rel, val, dig) = sealed(repo, ledger, &mut cs)?;
        draft.folded_rels.push(rel.clone());
        draft
            .planned_records
            .insert(rel, (RecordKind::ChangeState, val, dig));
    }
    Ok(())
}

/// `cs` as the record file the run writes: its path, its value and its digest.
fn sealed(
    repo: &Path,
    ledger: &Path,
    cs: &mut ChangeState,
) -> Result<(String, Value, String), CliError> {
    cs.envelope.schema = RecordKind::ChangeState.schema_version();
    let mut val = serde_json::to_value(&*cs).map_err(|e| {
        refused(
            "MIGRATION_INVALID",
            format!("cannot serialize change_state: {e}"),
        )
    })?;
    let dig = seal_value_digest(&mut val)?;
    let tier_rel = resolve_name(RecordKind::ChangeState, &val)
        .map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot name change_state: {e}"),
            )
        })?
        .relative_path(RecordKind::ChangeState.as_str(), "json");
    Ok((rel_slash(repo, &ledger.join(&tier_rel)), val, dig))
}
