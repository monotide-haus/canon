//! Stage 1: the fixity pre-check and the record generation upgrade (ledger and archive).

use canon_model::envelope::RecordKind;
use canon_model::records::PreservationObject;
use canon_store::partition::content_digest;
use canon_store::partition::resolve_name;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::Draft;
use super::Roots;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::migrate_058b::digests::extract_filename_digest8;
use crate::migrate_058b::digests::seal_value_digest;
use crate::migrate_058b::digests::sha256_prefixed;
use crate::migrate_058b::digests::verify_jcs_digest;
use crate::migrate_058b::files::collect_json_files;
use crate::migrate_058b::files::rel_slash;
use crate::migrate_058b::rewrite::extract_filename_key;
use crate::migrate_058b::ssh_retire::retire_record_ssh;
use crate::migrate_058b::ssh_retire::SshRetireAction;
use crate::migrate_058b::unmigrated::value_needs_migration;
use crate::migrate_058b::upgrade::parse_record_kind;
use crate::migrate_058b::upgrade::upgrade_record_value;

/// Every record file of the ledger and its archive: fixity pre-check, then the upgrade to 0.58b.
pub(crate) fn upgrade_records(
    repo: &Path,
    roots: &Roots,
    draft: &mut Draft,
) -> Result<(), CliError> {
    let Roots { ledger, archive } = roots;
    let Draft {
        writes_map,
        removals_set,
        input_sha256s,
        history_copies,
        unavailable_retirement_digests,
        local_only_retired_count,
        path_map,
        key_map,
        digest_map,
        planned_records,
        fixity_checked_objects,
        upgraded_rels,
        ssh_retirements,
        ..
    } = draft;

    // ------------------------------------------------------------------------
    // Step 1: Fixity pre-check + record generation upgrade (ledger & archive)
    // ------------------------------------------------------------------------
    let mut scan_roots = vec![(ledger.clone(), true)];
    if let Some(arch) = &archive {
        scan_roots.push((arch.clone(), false));
    }

    let mut fixity_failures: Vec<String> = Vec::new();
    let mut existing_files: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
    for (root_dir, is_ledger) in &scan_roots {
        for path in collect_json_files(root_dir)? {
            existing_files.push((root_dir.clone(), path, *is_ledger));
        }
    }
    existing_files.sort_by(|a, b| a.1.cmp(&b.1));

    for (tier_root, path, is_ledger) in &existing_files {
        let rel = rel_slash(repo, path);
        let raw_bytes = fs::read(path).map_err(|e| {
            refused("MIGRATION_INVALID", format!("cannot read `{rel}`: {e}"))
                .reason("FIXITY_FAILED")
        })?;
        let raw_hash = sha256_prefixed(&raw_bytes);
        let val: Value = match serde_json::from_slice(&raw_bytes) {
            Ok(v) => v,
            Err(e) => {
                fixity_failures.push(format!("{rel}: invalid JSON ({e})"));
                continue;
            }
        };

        let parsed_kind = val
            .get("kind")
            .and_then(Value::as_str)
            .and_then(parse_record_kind);

        // Fixity check (F2): every 0.58a/0.58b record (carries `digest` or post-0.58a generation,
        // including all 10 schema-2 0.58a kinds!) verifies RFC 8785 JCS `digest`; pre-0.58a records
        // verify their legacy filename digest8.
        let schema = val.get("schema").and_then(Value::as_u64).unwrap_or(0);
        let is_post_058a = val.get("digest").is_some()
            || parsed_kind.is_some_and(|k| {
                !canon_model::envelope_check::is_pre_058a_generation(
                    k,
                    u32::try_from(schema).unwrap_or(u32::MAX),
                )
            });
        if is_post_058a {
            if let Err(e) = verify_jcs_digest(&val) {
                fixity_failures.push(format!("{rel}: {e}"));
                continue;
            }
        } else if let Some(expected_suffix) = extract_filename_digest8(path) {
            let computed = content_digest(&val);
            let raw_digest8 = raw_hash
                .strip_prefix("sha256:")
                .map_or("", |h| &h[..8.min(h.len())]);
            if expected_suffix != computed && expected_suffix != raw_digest8 {
                fixity_failures.push(format!(
                    "{rel}: filename digest `{expected_suffix}` does not match content"
                ));
                continue;
            }
        }

        fixity_checked_objects.push(PreservationObject {
            r#ref: rel.clone(),
            digest: raw_hash.clone(),
        });

        let Some(kind) = parsed_kind else {
            continue;
        };

        let archived_change_state = !is_ledger && kind == RecordKind::ChangeState;
        if !value_needs_migration(&val) && !archived_change_state {
            let dig = val
                .get("digest")
                .and_then(Value::as_str)
                .unwrap_or(&raw_hash)
                .to_string();
            planned_records.insert(rel, (kind, val, dig));
            continue;
        }

        let old_digest = val
            .get("digest")
            .and_then(Value::as_str)
            .map(str::to_string);
        let old_digest8 = extract_filename_digest8(path).or_else(|| {
            old_digest.as_deref().map(|d| {
                let hex = d.strip_prefix("sha256:").unwrap_or(d);
                hex[..8.min(hex.len())].to_string()
            })
        });
        let v029_evidence_key_digest = (kind == RecordKind::Evidence).then(|| {
            let mut v029_val = val.clone();
            if let Some(obj) = v029_val.as_object_mut() {
                obj.insert(
                    "kind".to_string(),
                    Value::String(crate::migrate_names::v029::EVIDENCE_KIND.to_string()),
                );
            }
            (
                crate::migrate_names::v029::evidence_key(&v029_val),
                crate::migrate_names::v029::digest12(&v029_val),
            )
        });
        let mut upgraded = if value_needs_migration(&val) {
            upgrade_record_value(kind, &val)
        } else {
            val
        };

        // Handle SSH retirement on evidence / strategy records
        if let Some(ret_info) = retire_record_ssh(repo, &rel, &raw_bytes, &mut upgraded) {
            *ssh_retirements += 1;
            match ret_info {
                SshRetireAction::Tracked {
                    history_rel,
                    raw_sha,
                    bytes,
                } => {
                    writes_map.insert(history_rel.clone(), bytes);
                    history_copies.push((history_rel, raw_sha));
                }
                SshRetireAction::LocalOnly {
                    local_rel,
                    raw_sha,
                    bytes,
                } => {
                    writes_map.insert(local_rel, bytes);
                    *local_only_retired_count += 1;
                    let _ = raw_sha; // Never written to tracked preservation event!
                }
                SshRetireAction::UnavailableBytes { legacy_digest } => {
                    unavailable_retirement_digests.push(legacy_digest);
                }
            }
        }

        let old_key = extract_filename_key(path);
        let new_digest = seal_value_digest(&mut upgraded)?;
        let new_resolved = resolve_name(kind, &upgraded).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot name upgraded record `{rel}`: {e}"),
            )
        })?;
        let new_key = new_resolved.key.clone();
        let new_tier_rel = new_resolved.relative_path(kind.as_str(), "json");
        // `change_state` is never archived in 0.58b: move any archived `change_state` into the ledger.
        let dest_root = if kind == RecordKind::ChangeState {
            ledger
        } else {
            tier_root
        };
        let new_full = dest_root.join(&new_tier_rel);
        let new_rel = rel_slash(repo, &new_full);

        input_sha256s.push(format!("{rel}={raw_hash}"));
        path_map.insert(rel.clone(), (new_rel.clone(), new_digest.clone()));
        if let Some(ok) = old_key {
            if let Some(od8) = old_digest8 {
                key_map.insert((ok.clone(), od8), (new_key.clone(), new_digest.clone()));
            }
            if let Some(ref od) = old_digest {
                key_map.insert((ok, od.clone()), (new_key.clone(), new_digest.clone()));
            }
        }
        if let Some((v029_key, v029_dig12)) = v029_evidence_key_digest {
            key_map.insert((v029_key, v029_dig12), (new_key, new_digest.clone()));
        }
        if let Some(od) = old_digest {
            digest_map.insert(od, new_digest.clone());
        }
        if new_rel != rel {
            removals_set.insert(rel.clone());
        }
        upgraded_rels.push(new_rel.clone());
        planned_records.insert(new_rel, (kind, upgraded, new_digest));
    }

    if !fixity_failures.is_empty() {
        return Err(refused(
            "MIGRATION_INVALID",
            format!(
                "fixity pre-check failed on {} file(s); nothing was modified:\n{}",
                fixity_failures.len(),
                fixity_failures.join("\n")
            ),
        )
        .reason("FIXITY_FAILED")
        .hint(atip::Hint::text(
            "repair or restore the corrupted record files before running `canon migrate`",
        )));
    }

    Ok(())
}
