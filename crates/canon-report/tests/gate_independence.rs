//! Acceptance (s24 spec.md, "The scope-status panel is read-only
//! reporting and never a `canon gate` input"): adding the `##
//! Scope status` panel / `SNAPSHOT_TABLES` entry must not change
//! `canon gate check`'s verdicts — `canon-gate` reads nothing produced
//! by `canon-report`. That `canon-gate` does not depend on this crate is
//! the layer rule of `.agent-packs.yaml`, which the rust pack checks in
//! CI. What a dependency rule cannot see is a report output read by its
//! name, so this test scans `canon-gate`'s sources for this crate's name,
//! its `mart_*` outputs and `mart_scope_status` — mirroring
//! `crates/canon-cli/tests/plugin_sync.rs`'s forbidden-word scan for the
//! `porting` plugin. The BEHAVIORAL half (`canon gate check` verdicts
//! byte-identical before/after) is covered by
//! `crates/canon-cli/tests/plugin_sync.rs`/`plans_ingest.rs`
//! (tasks.md 6.4).

use std::path::{Path, PathBuf};

fn canon_gate_src_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/ parent")
        .join("canon-gate")
        .join("src")
}

fn rust_files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in
            std::fs::read_dir(&d).unwrap_or_else(|e| panic!("read_dir {}: {e}", d.display()))
        {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
    out
}

#[test]
fn no_canon_gate_source_file_references_canon_report_or_its_marts() {
    let gate_src = canon_gate_src_dir();
    let forbidden = [
        "canon_report",
        "canon-report",
        "mart_scope_status",
        "mart_trust_matrix",
        "mart_run_observability",
        "mart_role_memory",
        "mart_flywheel_funnel",
        "mart_review_burndown",
        "mart_review_rounds",
        "mart_review_totals",
    ];
    for path in rust_files_under(&gate_src) {
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        for needle in forbidden {
            assert!(
                !text.contains(needle),
                "canon-gate must never read a canon-report mart/output — found `{needle}` in {}",
                path.display()
            );
        }
    }
}
