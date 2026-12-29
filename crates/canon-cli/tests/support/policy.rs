//! A policy file for the tests.

use std::path::Path;

/// Writes the policy `text` of `repo` as one that was approved before every record, so its lint rules judge the records of a
/// fixture whatever their time. A text whose lint rules are wrong, which nobody can approve, is written without an approval.
pub fn put(repo: &Path, text: impl AsRef<str>) {
    let text = text.as_ref();
    if canon_gate::lint::problems_in(text).is_empty() {
        canon_gate::selftest::write_policy_always_in_force(repo, text);
        return;
    }
    std::fs::write(repo.join(".canon/policy.yaml"), text).unwrap();
    let approval = repo.join(".canon/policy.approval.json");
    if approval.exists() {
        std::fs::remove_file(approval).unwrap();
    }
}
