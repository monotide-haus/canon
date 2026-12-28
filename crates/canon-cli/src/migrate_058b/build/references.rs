//! Stage 4: the transitive closure of old-to-new references, and its verification.

use canon_model::envelope::RecordKind;
use canon_store::partition::resolve_name;
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;

use super::Draft;
use super::Roots;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::migrate_058b::digests::seal_value_digest;
use crate::migrate_058b::files::rel_slash;
use crate::migrate_058b::rewrite::rewrite_references_in_value;

/// Rewrites references to renamed records until nothing changes, and returns how many records it rewrote.
pub(crate) fn close_references(
    repo: &Path,
    roots: &Roots,
    draft: &mut Draft,
) -> Result<usize, CliError> {
    let Roots { ledger, archive } = roots;
    let Draft {
        removals_set,
        path_map,
        key_map,
        digest_map,
        planned_records,
        ..
    } = draft;

    // ------------------------------------------------------------------------
    // Step 4: Transitive `old_to_new` reference closure (fixed-point loop)
    // ------------------------------------------------------------------------
    let mut references_rewritten = 0usize;
    let max_rounds = planned_records.len().saturating_add(4);
    for round in 0..max_rounds {
        let mut changed_this_round: Vec<(String, String, RecordKind, Value, String)> = Vec::new();
        for (cur_rel, (kind, val, cur_dig)) in &*planned_records {
            if val.get("pointer").is_none()
                && val.get("checks").is_none()
                && val.get("pins").is_none()
                && val.get("status").is_none()
                && val.get("supersedes").is_none()
            {
                continue;
            }
            let mut cloned = val.clone();
            let touched = rewrite_references_in_value(&mut cloned, path_map, key_map, digest_map);
            if touched {
                let new_dig = seal_value_digest(&mut cloned)?;
                if new_dig != *cur_dig {
                    let tier_base = if *kind != RecordKind::ChangeState
                        && (cur_rel.contains("/archive/") || cur_rel.starts_with(".canon/archive/"))
                    {
                        archive.clone().unwrap_or_else(|| ledger.clone())
                    } else {
                        ledger.clone()
                    };
                    let tier_rel = resolve_name(*kind, &cloned)
                        .map_err(|e| {
                            refused(
                                "MIGRATION_INVALID",
                                format!("cannot rename referrer `{cur_rel}`: {e}"),
                            )
                        })?
                        .relative_path(kind.as_str(), "json");
                    let new_rel = rel_slash(repo, &tier_base.join(&tier_rel));
                    changed_this_round.push((cur_rel.clone(), new_rel, *kind, cloned, new_dig));
                }
            }
        }
        if changed_this_round.is_empty() {
            break;
        }
        if round + 1 == max_rounds {
            return Err(refused(
                "MIGRATION_INVALID",
                "reference rewrite cycle detected during transitive old_to_new closure",
            )
            .reason("REFERENCE_UNRESOLVED"));
        }
        for (old_rel, new_rel, kind, new_val, new_dig) in changed_this_round {
            let old_dig = planned_records
                .remove(&old_rel)
                .map_or_default(|(_, _, d)| d);
            if old_rel != new_rel {
                removals_set.insert(old_rel.clone());
            }
            path_map.insert(old_rel, (new_rel.clone(), new_dig.clone()));
            if !old_dig.is_empty() {
                digest_map.insert(old_dig, new_dig.clone());
            }
            planned_records.insert(new_rel, (kind, new_val, new_dig));
            references_rewritten += 1;
        }
    }

    Ok(references_rewritten)
}

/// Refuses a finding pointer or a `pins.evidence` that names no planned record.
pub(crate) fn verify_references(
    planned_records: &BTreeMap<String, (RecordKind, Value, String)>,
) -> Result<(), CliError> {
    // Build planned evidence `(key, digest)` lookup set for `pins.evidence` validation.
    let mut planned_evidence_pins: BTreeSet<(String, String)> = BTreeSet::new();
    for (kind, val, dig) in planned_records.values() {
        if *kind == RecordKind::Evidence {
            if let Ok(name) = resolve_name(RecordKind::Evidence, val) {
                planned_evidence_pins.insert((name.key.clone(), dig.clone()));
                let hex = dig.strip_prefix("sha256:").unwrap_or(dig.as_str());
                let dig8 = &hex[..8.min(hex.len())];
                planned_evidence_pins.insert((name.key, dig8.to_string()));
            }
        }
    }

    // Verify every finding `pointer` and legacy `pins.evidence` in `planned_records` resolves cleanly
    // to a planned record with matching digest (`REFERENCE_UNRESOLVED` on dangling or mismatched targets per F2).
    for (cur_rel, (_kind, val, _cur_dig)) in planned_records {
        if let Some(ptr) = val.get("pointer").and_then(Value::as_object) {
            if let Some(target_path) = ptr.get("path").and_then(Value::as_str) {
                if target_path.starts_with(".canon/ledger/")
                    || target_path.starts_with(".canon/archive/")
                {
                    let Some((_tk, _tv, target_dig)) = planned_records.get(target_path) else {
                        return Err(refused(
                            "MIGRATION_INVALID",
                            format!(
                                "finding `{cur_rel}` pointer references unresolved record `{target_path}`"
                            ),
                        )
                        .reason("REFERENCE_UNRESOLVED"));
                    };
                    if let Some(expected_dig) = ptr.get("digest").and_then(Value::as_str) {
                        if expected_dig != target_dig {
                            return Err(refused(
                                "MIGRATION_INVALID",
                                format!(
                                    "finding `{cur_rel}` pointer digest `{expected_dig}` does not match `{target_path}` (`{target_dig}`)"
                                ),
                            )
                            .reason("REFERENCE_UNRESOLVED"));
                        }
                    }
                }
            }
        }
        if let Some(ev_pins) = val
            .get("pins")
            .and_then(Value::as_object)
            .and_then(|p| p.get("evidence"))
            .and_then(Value::as_array)
        {
            for item in ev_pins {
                if let Some(eobj) = item.as_object() {
                    if let (Some(k), Some(d)) = (
                        eobj.get("key").and_then(Value::as_str),
                        eobj.get("digest").and_then(Value::as_str),
                    ) {
                        let d_hex = d.strip_prefix("sha256:").unwrap_or(d);
                        let d_short = &d_hex[..8.min(d_hex.len())];
                        if !planned_evidence_pins.contains(&(k.to_string(), d.to_string()))
                            && !planned_evidence_pins
                                .contains(&(k.to_string(), d_short.to_string()))
                        {
                            return Err(refused(
                                "MIGRATION_INVALID",
                                format!(
                                    "record `{cur_rel}` pins.evidence references unresolved evidence (`{k}`, `{d}`)"
                                ),
                            )
                            .reason("REFERENCE_UNRESOLVED"));
                        }
                    }
                }
            }
        }
    }

    Ok(())
}
