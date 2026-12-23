//! Advisory mode (0.62) for the tests: the policy key and the approval that switches it on, with any dates.

use std::path::Path;

use chrono::{Duration, Utc};

/// Declare advisory mode in `repo`'s policy with `until` that many days from today, and write the approval of that policy
/// as `canon policy approve` writes it, dated `approved` days from now (negative: in the past). The command itself takes
/// no date, so a mode that has ended can only be made this way.
pub fn set_mode(repo: &Path, until: i64, approved: i64) {
    let path = repo.join(".canon/policy.yaml");
    let base: String = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("advisory:"))
        .map(|line| format!("{line}\n"))
        .collect();
    let until = (Utc::now() + Duration::days(until)).date_naive();
    let policy = format!("{base}advisory: {{ until: {until}, reason: record only }}\n");
    std::fs::write(&path, &policy).unwrap();
    let approval = serde_json::json!({
        "policy_digest": canon_cli::policy_approval::policy_digest(policy.as_bytes()),
        "approved_by": "Ana",
        "approved_at": (Utc::now() + Duration::days(approved)).to_rfc3339(),
        "note": "ok"
    });
    std::fs::write(
        repo.join(".canon/policy.approval.json"),
        format!("{approval}\n"),
    )
    .unwrap();
}
