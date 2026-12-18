//! `canon-0-35-crate-1-2`, seen from canon: the `atip` crate's table of reserved codes and its field rules, as canon registers and declares them.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;

use serde_json::Value;

fn canon(dir: &Path, args: &[&str]) -> Value {
    let output = hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env_remove("CANON_ROLE")
        .output()
        .expect("spawn canon");
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{args:?}: {error}: {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

/// atip.crate12.14: the core codes canon registers, as `canon schema --errors` prints them, have the refused and retryable of the crate's core
/// table (ATIP-0002 4.1), every universal code is registered, and the one core code canon leaves out is the idempotency conflict.
#[test]
fn atip_crate12_14_the_core_codes_canon_registers_have_the_refused_and_retryable_of_the_crates_table(
) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let registry = canon(dir.path(), &["schema", "--errors", "--json"]);
    let rows: std::collections::BTreeMap<&str, (bool, bool)> = registry["data"]["errors"]
        .as_array()
        .expect("the registry")
        .iter()
        .map(|row| {
            (
                row["code"].as_str().expect("a code"),
                (
                    row["refused"].as_bool().expect("refused"),
                    row["retryable"].as_bool().expect("retryable"),
                ),
            )
        })
        .collect();
    for code in atip::condition::UNIVERSAL_CODES {
        assert!(rows.contains_key(code), "{code} is registered");
    }
    let mut left_out = Vec::new();
    for core in &atip::condition::CORE_CODES {
        match rows.get(core.code) {
            Some(row) => assert_eq!(
                *row,
                (core.refused, core.retryable),
                "{}: canon registers it as the table has it",
                core.code
            ),
            None => left_out.push(core.code),
        }
    }
    assert!(
        left_out.is_empty(),
        "canon registers every core code including IDEMPOTENCY_KEY_CONFLICT: {left_out:?}"
    );
}
