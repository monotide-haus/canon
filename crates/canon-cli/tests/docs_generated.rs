//! T14: the derived documentation blocks (role command lists, the website's
//! CLI tables, the CHANGELOG's removed-spellings tables) equal what the spec
//! renders in their machine content (`doc_gen::machine`: usage and example
//! lines, table cells, old and new spellings; not the sentences taken from
//! the spec's summaries). `CANON_BLESS_DOCS=1 cargo test -p canon-cli --test
//! docs_generated` rewrites the full blocks; see `tests/doc_gen/mod.rs` for
//! the marker convention.

mod doc_gen;

use std::fs;

#[test]
fn website_generated_01_every_generated_block_is_what_the_spec_renders() {
    let spec = canon_cli::spec::generate();
    let bless = std::env::var_os("CANON_BLESS_DOCS").is_some();
    let mut stale = Vec::new();
    for path in doc_gen::doc_files() {
        let on_disk = fs::read_to_string(&path).expect("read doc");
        let generated = doc_gen::regenerate(&spec, &path).unwrap_or_else(|e| panic!("{e}"));
        if bless {
            if generated != on_disk {
                fs::write(&path, generated).expect("write doc");
            }
        } else {
            let mdx = path.extension().is_some_and(|e| e == "mdx");
            if doc_gen::machine(&generated, mdx) != doc_gen::machine(&on_disk, mdx) {
                stale.push(doc_gen::rel_of(&path));
            }
        }
    }
    assert!(
        stale.is_empty(),
        "generated blocks are out of date in {stale:?}; run CANON_BLESS_DOCS=1 cargo test -p canon-cli --test docs_generated and commit"
    );
}

#[test]
fn the_files_that_need_blocks_have_them() {
    let spec = canon_cli::spec::generate();
    let files: Vec<String> = doc_gen::doc_files()
        .iter()
        .map(|p| doc_gen::rel_of(p))
        .collect();
    for role in ["planner", "implementer", "reviewer", "orchestrator"] {
        let rel = format!("canon/skills/reference/role-{role}.md");
        assert!(files.contains(&rel), "{rel} is missing");
    }
    for rel in [
        "packages/website/src/content/docs/cli.mdx",
        "packages/website/src/content/docs/ko/cli.mdx",
    ] {
        assert!(files.iter().any(|f| f == rel), "{rel} is missing");
        let groups = doc_gen::groups(&spec);
        assert!(!groups.is_empty(), "{groups:?}");
    }
}

/// 0.50 (#171): the removed-spellings tables are generated, and what the files hold is the generated text byte for byte (the check
/// above compares the spellings only, so a sentence of the `What changed` column could drift from the table in code).
#[test]
fn atip_release050_07_the_removed_tables_are_byte_identical_to_the_generated_ones() {
    let spec = canon_cli::spec::generate();
    let bless = std::env::var_os("CANON_BLESS_DOCS").is_some();
    let mut drifted = Vec::new();
    let mut seen = 0;
    for path in doc_gen::doc_files() {
        let text = fs::read_to_string(&path).expect("read doc");
        let mdx = path.extension().is_some_and(|e| e == "mdx");
        for name in [
            "removed",
            "removed-031",
            "removed-049",
            "removed-051",
            "removed-054",
            "removed-063",
            "removed-071",
        ] {
            let Some(body) = doc_gen::block_body(&text, name, mdx) else {
                continue;
            };
            seen += 1;
            let generated =
                doc_gen::render(&spec, name, false).expect("a removed block is generated");
            if body != generated && !bless {
                drifted.push(format!("{} {name}", doc_gen::rel_of(&path)));
            }
        }
    }
    assert!(
        seen >= 7,
        "the CHANGELOG carries the removed, removed-031, removed-049, removed-051, removed-054, removed-063 and removed-071 blocks"
    );
    assert!(
        drifted.is_empty(),
        "generated removed tables differ from the files in {drifted:?}; run CANON_BLESS_DOCS=1 cargo test -p canon-cli --test docs_generated and commit"
    );
}

/// A row whose spelling nothing replaced prints `none` and its reason, and a table of other rows prints none of that.
#[test]
fn atip_release050_08_a_row_with_no_successor_prints_none_and_its_reason() {
    let spec = serde_json::json!({ "removed": [
        { "kind": "command", "old": "old thing", "scope": [], "new": "none", "note": "nothing does that now", "since": "0.49.0", "from": "0.48.1", "to": "0.49.0" },
        { "kind": "command", "old": "old other", "scope": [], "new": "other get", "note": "", "since": "0.49.0", "from": "0.48.1", "to": "0.49.0" },
    ] });
    let table = doc_gen::removed_table(&spec, "0.49.0");
    let rows: Vec<&str> = table.lines().collect();
    assert_eq!(
        rows[0],
        "| 0.48.1 spelling | 0.49.0 spelling | What changed |"
    );
    assert_eq!(
        rows[2],
        "| `canon old thing` | none | nothing does that now |"
    );
    assert_eq!(rows[3], "| `canon old other` | `canon other get` |  |");
}
