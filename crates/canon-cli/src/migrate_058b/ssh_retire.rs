//! Retiring the SSH signature of one record.

use canon_model::approval::RetiredApproval;
use canon_model::paths;
use serde_json::Value;
use std::path::Path;

use super::digests::sha256_prefixed;
use super::git_state::is_git_ignored;
use super::git_state::is_git_tracked;

pub(crate) enum SshRetireAction {
    Tracked {
        history_rel: String,
        raw_sha: String,
        bytes: Vec<u8>,
    },
    LocalOnly {
        local_rel: String,
        raw_sha: String,
        bytes: Vec<u8>,
    },
    UnavailableBytes {
        legacy_digest: String,
    },
}

pub(crate) fn retire_record_ssh(
    repo: &Path,
    rel_path: &str,
    raw_bytes: &[u8],
    val: &mut Value,
) -> Option<SshRetireAction> {
    let obj = val.as_object_mut()?;

    // Source 1: EvidenceRecord `approval.signature`
    if let Some(approval) = obj.get_mut("approval").and_then(Value::as_object_mut) {
        let has_sig = approval
            .get("signature")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        if has_sig && approval.get("retired").is_none() {
            let raw_sha = sha256_prefixed(raw_bytes);
            let full = repo.join(rel_path);
            let tracked = is_git_tracked(repo, &full) && !is_git_ignored(repo, &full);
            approval.remove("signature");
            if tracked {
                let history_rel = format!("{}/{rel_path}", paths::HISTORY_057_DIR);
                let retired = RetiredApproval {
                    history_path: Some(history_rel.clone()),
                    raw_sha256: Some(raw_sha.clone()),
                    local_only: None,
                    legacy_approval_digest: None,
                    bytes_unavailable: None,
                };
                if let Ok(rv) = serde_json::to_value(retired) {
                    approval.insert("retired".to_string(), rv);
                }
                return Some(SshRetireAction::Tracked {
                    history_rel,
                    raw_sha,
                    bytes: raw_bytes.to_vec(),
                });
            }
            let local_rel = format!("{}/{rel_path}", paths::LEARN_HISTORY_057_DIR);
            let retired = RetiredApproval {
                history_path: None,
                raw_sha256: None,
                local_only: Some(true),
                legacy_approval_digest: None,
                bytes_unavailable: None,
            };
            if let Ok(rv) = serde_json::to_value(retired) {
                approval.insert("retired".to_string(), rv);
            }
            return Some(SshRetireAction::LocalOnly {
                local_rel,
                raw_sha,
                bytes: raw_bytes.to_vec(),
            });
        }
    }

    // Source 2: StrategyItem `promotion_approval.signature`
    if let Some(promo) = obj
        .get_mut("promotion_approval")
        .and_then(Value::as_object_mut)
    {
        let has_sig = promo
            .get("signature")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        if has_sig && promo.get("retired").is_none() {
            let raw_sha = sha256_prefixed(raw_bytes);
            let full = repo.join(rel_path);
            let tracked = is_git_tracked(repo, &full) && !is_git_ignored(repo, &full);
            promo.remove("signature");
            if tracked {
                let history_rel = format!("{}/{rel_path}", paths::HISTORY_057_DIR);
                let retired = RetiredApproval {
                    history_path: Some(history_rel.clone()),
                    raw_sha256: Some(raw_sha.clone()),
                    local_only: None,
                    legacy_approval_digest: None,
                    bytes_unavailable: None,
                };
                if let Ok(rv) = serde_json::to_value(retired) {
                    promo.insert("retired".to_string(), rv);
                }
                return Some(SshRetireAction::Tracked {
                    history_rel,
                    raw_sha,
                    bytes: raw_bytes.to_vec(),
                });
            }
            let local_rel = format!("{}/{rel_path}", paths::LEARN_HISTORY_057_DIR);
            let retired = RetiredApproval {
                history_path: None,
                raw_sha256: None,
                local_only: Some(true),
                legacy_approval_digest: None,
                bytes_unavailable: None,
            };
            if let Ok(rv) = serde_json::to_value(retired) {
                promo.insert("retired".to_string(), rv);
            }
            return Some(SshRetireAction::LocalOnly {
                local_rel,
                raw_sha,
                bytes: raw_bytes.to_vec(),
            });
        }
    }

    // Source 3: StrategyItem `rollback.approval_digest` (or legacy `rollback_approval.approval_digest`, bytes unavailable)
    let rollback_val = if obj.get("rollback").is_some() {
        obj.get_mut("rollback")
    } else if let Some(legacy_rb) = obj.remove("rollback_approval") {
        obj.insert("rollback".to_string(), legacy_rb);
        obj.get_mut("rollback")
    } else {
        None
    };
    if let Some(rollback) = rollback_val.and_then(Value::as_object_mut) {
        if let Some(legacy_dig) = rollback
            .get("approval_digest")
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            if rollback.get("retired").is_none() {
                rollback.remove("approval_digest");
                let retired = RetiredApproval {
                    history_path: None,
                    raw_sha256: None,
                    local_only: None,
                    legacy_approval_digest: Some(legacy_dig.clone()),
                    bytes_unavailable: Some(true),
                };
                if let Ok(rv) = serde_json::to_value(retired) {
                    rollback.insert("retired".to_string(), rv);
                }
                return Some(SshRetireAction::UnavailableBytes {
                    legacy_digest: legacy_dig,
                });
            }
        }
    }

    None
}
