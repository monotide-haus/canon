//! Stage 2: retiring the standalone SSH files of the learn strategy roots.

use canon_model::paths;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::Draft;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::migrate_058b::digests::sha256_prefixed;
use crate::migrate_058b::files::rel_slash;
use crate::migrate_058b::git_state::is_git_ignored;
use crate::migrate_058b::git_state::is_git_tracked;
use crate::migrate_058b::unmigrated::collect_legacy_strategy_ssh_files;
use crate::migrate_058b::unmigrated::extract_strategy_md_legacy_approval_digest;

/// Retires the SSH files that stand alone in the learn strategy roots.
pub(crate) fn retire_strategy_files(repo: &Path, draft: &mut Draft) -> Result<(), CliError> {
    let Draft {
        writes_map,
        removals_set,
        history_copies,
        unavailable_retirement_digests,
        local_only_retired_count,
        path_map,
        ssh_retirements,
        ..
    } = draft;

    // ------------------------------------------------------------------------
    // Step 2: Retire standalone SSH files in learn strategy roots (visibility-preserving)
    // ------------------------------------------------------------------------
    let mut local_manifest_entries: BTreeMap<String, String> = BTreeMap::new();
    for strat_file in collect_legacy_strategy_ssh_files(repo)? {
        let rel = rel_slash(repo, &strat_file);
        if path_map.contains_key(&rel) {
            continue;
        }
        if strat_file.extension().and_then(|e| e.to_str()) == Some("md") {
            let text = canon_store::eio::read_to_string(&strat_file)
                .map_err(|e| refused("MIGRATION_INVALID", format!("cannot read `{rel}`: {e}")))?;
            if let Some(legacy_dig) = extract_strategy_md_legacy_approval_digest(&text) {
                // Active git-tier strategy markdown with digest-only legacy `approval_digest`
                // (`bytes_unavailable: true` per F2): retire frontmatter digest in place.
                let retired_text = text.replacen("approval_digest:", "retired_approval_digest:", 1);
                writes_map.insert(rel, retired_text.into_bytes());
                unavailable_retirement_digests.push(legacy_dig);
                *ssh_retirements += 1;
            }
            continue;
        }
        let raw_bytes = fs::read(&strat_file)
            .map_err(|e| refused("MIGRATION_INVALID", format!("cannot read `{rel}`: {e}")))?;
        let raw_hash = sha256_prefixed(&raw_bytes);
        let tracked = is_git_tracked(repo, &strat_file) && !is_git_ignored(repo, &strat_file);
        if tracked {
            let hist_rel = format!("{}/{rel}", paths::HISTORY_057_DIR);
            writes_map.insert(hist_rel.clone(), raw_bytes);
            history_copies.push((hist_rel, raw_hash));
        } else {
            let local_rel = format!("{}/{rel}", paths::LEARN_HISTORY_057_DIR);
            writes_map.insert(local_rel.clone(), raw_bytes);
            local_manifest_entries.insert(local_rel, raw_hash);
            *local_only_retired_count += 1;
        }
        removals_set.insert(rel);
        *ssh_retirements += 1;
    }
    if !local_manifest_entries.is_empty() {
        let manifest_bytes = serde_json::to_vec_pretty(&local_manifest_entries).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot encode learn history manifest: {e}"),
            )
        })?;
        writes_map.insert(
            paths::LEARN_HISTORY_057_MANIFEST.to_string(),
            manifest_bytes,
        );
    }

    Ok(())
}
