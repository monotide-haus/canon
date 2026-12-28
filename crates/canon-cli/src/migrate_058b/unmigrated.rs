//! Detection of records, progress rows and strategy files that still wait for the 0.58b migration.

use canon_model::envelope::RecordKind;
use canon_model::paths;
use canon_model::records::ChangeDecision;
use canon_store::sqlite_tier::SqliteTier;
use canon_store::tier::StoredRow;
use serde_json::Map;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::approved_lines::collect_approved_lines;
use super::files::collect_all_files;
use super::files::collect_json_files;
use super::files::rel_slash;
use super::upgrade::parse_record_kind;
use crate::cli_error::CliError;

/// Inspect all local surfaces (ledger, archive, briefs, approval-relay.json, learn strategies,
/// and `.canon/progress.db`) for the first unmigrated item. Fails closed on I/O or SQLite errors.
pub fn find_unmigrated_item(repo: &Path) -> Result<Option<String>, CliError> {
    if let Some(found) = find_unmigrated_in_tree(repo)? {
        return Ok(Some(found));
    }
    // Surface 2: local `.canon/progress.db`
    let db_path = repo.join(paths::PROGRESS_DB_FILE);
    if db_path.is_file() {
        let tier = SqliteTier::connect_read_only(&db_path).map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot inspect `{}` for 0.58b format migration: {e}",
                db_path.display()
            ))
        })?;
        let rows = tier.all_rows().map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot read rows from `{}` for 0.58b format migration: {e}",
                db_path.display()
            ))
        })?;
        for row in rows {
            if row_needs_upgrade(&row) {
                return Ok(Some(format!(
                    "{} row ({}, {}) at legacy schema",
                    paths::PROGRESS_DB_FILE,
                    row.kind,
                    row.id
                )));
            }
        }
    }
    Ok(None)
}

/// Inspect a repository tree for unmigrated tracked/local-strategy files. Fails closed on I/O errors.
fn find_unmigrated_in_tree(root: &Path) -> Result<Option<String>, CliError> {
    // 1. Ledger + archive records
    let ledger = canon_gate::GateCtx::from_repo(root).ledger_root;
    let mut scan_roots = vec![(ledger.clone(), true)];
    if let Some(archive) = canon_store::archive::archive_root_of(&ledger) {
        scan_roots.push((archive, false));
    }
    for (dir, is_ledger) in scan_roots {
        for path in collect_json_files(&dir)? {
            if !is_ledger
                && path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    == Some("kind=change_state")
            {
                return Ok(Some(rel_slash(root, &path)));
            }
            if record_file_needs_migration(&path)? {
                return Ok(Some(rel_slash(root, &path)));
            }
        }
    }

    // 2. Briefs: `approval-relay.json` or `Approved:` lines without backing `change_state` approved record
    let changes_dir = root.join(paths::CHANGES_DIR);
    if changes_dir.is_dir() {
        let states = crate::change_state::local_states(root);
        let entries = fs::read_dir(&changes_dir).map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot inspect `{}` for 0.58b format migration: {e}",
                changes_dir.display()
            ))
        })?;
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for change_dir in dirs {
            let brief = change_dir.join("brief.md");
            let relay = crate::approval_relay::path(&brief);
            if relay.is_file() {
                return Ok(Some(rel_slash(root, &relay)));
            }
            if brief.is_file() {
                let text = canon_store::eio::read_to_string(&brief).map_err(|e| {
                    crate::read_cause::repo_error(format!(
                        "cannot read `{}` for 0.58b format migration: {e}",
                        brief.display()
                    ))
                })?;
                if !collect_approved_lines(&text).is_empty() {
                    let slug = change_dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default();
                    let has_backing = states.iter().any(|s| {
                        s.change_id.as_str() == slug
                            && s.state == ChangeDecision::Approved
                            && s.envelope.schema >= RecordKind::ChangeState.schema_version()
                    });
                    if !has_backing {
                        return Ok(Some(rel_slash(root, &brief)));
                    }
                }
            }
        }
    }

    // 3. Learn strategy roots (legacy SSH promotion approval files)
    if let Some(strat_file) = collect_legacy_strategy_ssh_files(root)?.into_iter().next() {
        return Ok(Some(rel_slash(root, &strat_file)));
    }

    Ok(None)
}

fn record_file_needs_migration(path: &Path) -> Result<bool, CliError> {
    let text = canon_store::eio::read_to_string(path).map_err(|e| {
        crate::read_cause::repo_error(format!(
            "cannot read record `{}` during 0.58b format inspection: {e}",
            path.display()
        ))
    })?;
    let Ok(val) = serde_json::from_str::<Value>(&text) else {
        return Ok(true);
    };
    Ok(value_needs_migration(&val))
}

pub(crate) fn value_needs_migration(val: &Value) -> bool {
    let Some(obj) = val.as_object() else {
        return true;
    };
    let Some(kind_str) = obj.get("kind").and_then(Value::as_str) else {
        return true;
    };
    let Some(kind) = parse_record_kind(kind_str) else {
        return false;
    };
    let schema = obj.get("schema").and_then(Value::as_u64).unwrap_or(0);
    if schema < u64::from(kind.schema_version()) {
        return true;
    }
    if obj.get("digest").and_then(Value::as_str).is_none() {
        return true;
    }
    // Check unretired legacy SSH signature on evidence or strategy approval
    if has_unretired_ssh_signature(obj) {
        return true;
    }
    false
}

pub(crate) fn row_needs_upgrade(row: &StoredRow) -> bool {
    value_needs_migration(&row.body)
}

fn has_unretired_ssh_signature(obj: &Map<String, Value>) -> bool {
    if let Some(approval) = obj.get("approval").and_then(Value::as_object) {
        let has_sig = approval
            .get("signature")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        let has_retired = approval.get("retired").is_some_and(|v| !v.is_null());
        if has_sig && !has_retired {
            return true;
        }
    }
    if let Some(promotion) = obj.get("promotion_approval").and_then(Value::as_object) {
        let has_sig = promotion
            .get("signature")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        let has_retired = promotion.get("retired").is_some_and(|v| !v.is_null());
        if has_sig && !has_retired {
            return true;
        }
    }
    for key in ["rollback", "rollback_approval"] {
        if let Some(rollback) = obj.get(key).and_then(Value::as_object) {
            let has_legacy = rollback
                .get("approval_digest")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            let has_retired = rollback.get("retired").is_some_and(|v| !v.is_null());
            if has_legacy && !has_retired {
                return true;
            }
        }
    }
    false
}

/// Collect detached `.sig` or SSH-signed files under configured learn strategy roots.
pub(crate) fn collect_legacy_strategy_ssh_files(repo: &Path) -> Result<Vec<PathBuf>, CliError> {
    let mut dirs = Vec::new();
    let canon_yaml = repo.join("canon.yaml");
    if let Ok(text) = canon_store::eio::read_to_string(&canon_yaml) {
        if let Ok(cfg) = canon_learn::LearnConfig::from_manifest(&text) {
            dirs.push(repo.join(&cfg.strategies_root));
            dirs.push(repo.join(&cfg.root).join("strategies"));
        }
    }
    if dirs.is_empty() {
        dirs.push(repo.join(paths::STRATEGIES_DIR));
        dirs.push(repo.join(paths::LEARN_DIR).join("strategies"));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        for file in collect_all_files(&dir)? {
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            let is_ssh_sig = name.ends_with(".sig")
                || (name.ends_with(".json") && {
                    canon_store::eio::read_to_string(&file)
                        .ok()
                        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                        .and_then(|v| v.as_object().cloned())
                        .is_some_and(|o| {
                            o.get("signature")
                                .and_then(Value::as_str)
                                .is_some_and(|s| s.contains("BEGIN SSH SIGNATURE"))
                                || has_unretired_ssh_signature(&o)
                        })
                })
                || (name.ends_with(".md") && strategy_md_has_legacy_approval_digest(&file));
            if is_ssh_sig && seen.insert(file.clone()) {
                out.push(file);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Returns `Some(digest)` when a git-tier strategy `.md` file carries a legacy frontmatter
/// `approval_digest:` without a `retired_approval_digest:` marker (0.58b F2).
pub(crate) fn extract_strategy_md_legacy_approval_digest(text: &str) -> Option<String> {
    let rest = text.strip_prefix("---\n")?;
    let end = rest.find("\n---\n")?;
    let front = &rest[..end];
    if front
        .lines()
        .any(|l| l.trim_start().starts_with("retired_approval_digest:"))
    {
        return None;
    }
    for line in front.lines() {
        if let Some(val) = line.trim_start().strip_prefix("approval_digest:") {
            let trimmed = val.trim().trim_matches('"').trim_matches('\'');
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn strategy_md_has_legacy_approval_digest(path: &Path) -> bool {
    canon_store::eio::read_to_string(path)
        .ok()
        .and_then(|t| extract_strategy_md_legacy_approval_digest(&t))
        .is_some()
}
