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
    // Its lint rules held before every record.
    canon_gate::selftest::write_policy_always_in_force(repo, &policy);
    let file = repo.join(".canon/policy.approval.json");
    let mut approval: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    approval["approved_by"] = "Ana".into();
    approval["approved_at"] = (Utc::now() + Duration::days(approved)).to_rfc3339().into();
    approval["note"] = "ok".into();
    std::fs::write(file, format!("{approval}\n")).unwrap();
}
