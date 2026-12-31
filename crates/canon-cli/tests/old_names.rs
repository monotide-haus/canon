//! The names from before canon 0.51 (F9 of `canon-0-51-remote-mode`): `hot`, the old name of the progress database, and `cold` as a
//! store, stand only where `fixtures/old-name-allowlist.txt` lets them, in every tracked file, in `canon schema --json` and in the web
//! documents of both languages. Generated text that names an old spelling on purpose (the `removed` members of the spec, the
//! `canon:generated removed-*` blocks in both comment forms) is skipped by its structure.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;
use std::process::Command;

use regex::Regex;
use serde_json::Value;

/// The old spellings. English prose such as "hot deals" or "builds cold" does not match. The brief's `(?<![A-Za-z])` is
/// written `(?:^|[^A-Za-z])`, which matches the same lines without a look-behind (the `regex` crate has none).
const PATTERN: &str = concat!(
    r#"hot\.db|hot_db|hotStore|hot_store|HotStore|HotTier|HOT_DB|HOT_ROOT|hot-store|hot store|stg_hot|Placement::Hot|"hot"|'hot'|"#,
    r#"(?:^|[^A-Za-z])hot/|hot_root|fold_hot|materialize_hot|hot[ _-](db|tier|rung)\b|`hot`|"#,
    r#"(?:^|[^A-Za-z])hot (database|file|path|rows?|records?)|hot (데이터베이스|저장소)|\bhot_path|\.hot\(|"#,
    r#"tiers\.cold|to: cold|cold[ _-]?(tier|rung|store)"#,
);

fn pattern() -> Regex {
    Regex::new(PATTERN).expect("the pattern compiles")
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the workspace root")
}

/// The allowlist: `(entry, is a directory)`.
fn allowlist() -> Vec<(String, bool)> {
    let text = std::fs::read_to_string(
        root().join("crates/canon-cli/tests/fixtures/old-name-allowlist.txt"),
    )
    .expect("read the allowlist");
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| (line.trim_end_matches('/').to_string(), line.ends_with('/')))
        .collect()
}

fn allowed(path: &str, list: &[(String, bool)]) -> bool {
    list.iter().any(|(entry, dir)| {
        if *dir {
            path.strip_prefix(entry.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        } else {
            path == entry
        }
    })
}

/// `text` without its `canon:generated removed-*` blocks (`<!-- … -->` and the MDX `{/* … */}` markers alike).
fn without_removed_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        let marker = line.contains("canon:generated removed-");
        if marker && line.contains(" begin") {
            inside = true;
        }
        if inside {
            out.push('\n');
        } else {
            out.push_str(line);
        }
        if marker && line.contains(" end") {
            inside = false;
        }
    }
    out
}

/// `value` without any member named `removed`, at any depth.
fn without_removed_members(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("removed");
            for member in map.values_mut() {
                without_removed_members(member);
            }
        }
        Value::Array(items) => {
            for item in items {
                without_removed_members(item);
            }
        }
        _ => {}
    }
}

/// The lines of `text` (a file at `path`) that spell an old name, as `path:line: text`, after the structural skips.
fn hits(pattern: &Regex, path: &str, text: &str) -> Vec<String> {
    let text = if Path::new(path).extension().is_some_and(|ext| ext == "json") {
        match serde_json::from_str::<Value>(text) {
            Ok(mut value) => {
                without_removed_members(&mut value);
                serde_json::to_string_pretty(&value).expect("a JSON value prints")
            }
            Err(_) => text.to_string(),
        }
    } else {
        without_removed_blocks(text)
    };
    text.lines()
        .enumerate()
        .filter(|(_, line)| pattern.is_match(line))
        .map(|(index, line)| format!("{path}:{}: {}", index + 1, line.trim()))
        .collect()
}

fn tracked_files() -> Vec<String> {
    let out = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root())
        .output()
        .expect("run git ls-files");
    assert!(
        out.status.success(),
        "git ls-files: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("paths are UTF-8")
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect()
}

/// F9: no tracked file outside the allowlist spells an old name; the web documents of both languages are tracked files and are read here.
#[test]
fn remote_release051_31_no_tracked_file_outside_the_allowlist_spells_a_name_from_before_0_51() {
    let (pattern, list) = (pattern(), allowlist());
    let mut found = Vec::new();
    for path in tracked_files() {
        if allowed(&path, &list) {
            continue;
        }
        // A file the work tree deleted is not there to read; a binary file holds no name.
        let Ok(text) = std::fs::read_to_string(root().join(&path)) else {
            continue;
        };
        found.extend(hits(&pattern, &path, &text));
    }
    assert!(
        found.is_empty(),
        "old names outside crates/canon-cli/tests/fixtures/old-name-allowlist.txt:\n{}",
        found.join("\n")
    );
}

/// F9: every entry of the allowlist is a tracked file or directory, so the list cannot keep a path nothing holds.
#[test]
fn remote_release051_32_every_allowlist_entry_names_a_tracked_path() {
    let files = tracked_files();
    let stale: Vec<String> = allowlist()
        .into_iter()
        .filter(|(entry, dir)| {
            !files
                .iter()
                .any(|path| allowed(path, &[(entry.clone(), *dir)]))
        })
        .map(|(entry, _)| entry)
        .collect();
    assert!(
        stale.is_empty(),
        "allowlist entries that name no tracked path: {stale:?}"
    );
}

/// F9: `canon schema --json` spells no old name outside its `removed` members.
#[test]
fn remote_release051_33_canon_schema_spells_no_name_from_before_0_51_outside_removed() {
    let out = hermetic::canon()
        .args(["schema", "--json"])
        .output()
        .expect("run canon schema");
    assert!(
        out.status.success(),
        "canon schema --json: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let found = hits(
        &pattern(),
        "canon-schema.json",
        &String::from_utf8(out.stdout).expect("UTF-8"),
    );
    assert!(
        found.is_empty(),
        "old names in canon schema --json:\n{}",
        found.join("\n")
    );
}

/// F9: the structural skips hide only what they name: an old name next to a `removed` member or after a removed block is still found.
#[test]
fn remote_release051_34_a_skipped_block_or_member_does_not_hide_the_rest_of_the_file() {
    let pattern = pattern();
    let html = "intro\n<!-- canon:generated removed-049 begin -->\n| `.canon/hot.db` | gone |\n<!-- canon:generated removed-049 end -->\nthe `hotStore` member\n";
    assert_eq!(
        hits(&pattern, "CHANGELOG.md", html),
        ["CHANGELOG.md:5: the `hotStore` member"]
    );
    let mdx = "{/* canon:generated removed-049 begin */}\n| hot.db |\n{/* canon:generated removed-049 end */}\n<Card title=\"hot database — sqlite\" />\n";
    assert_eq!(
        hits(&pattern, "cli.mdx", mdx),
        ["cli.mdx:4: <Card title=\"hot database — sqlite\" />"]
    );
    let json = r#"{"removed": [{"old": "hotStore"}], "schemas": {"RunReport": {"properties": {"hotStore": {}}}}}"#;
    let found = hits(&pattern, "canon.cli.json", json);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("\"hotStore\""), "{found:?}");
    assert!(
        hits(
            &pattern,
            "notes.md",
            "hot deals, builds cold, a snapshot recorded at noon, snapshot_paths()\n"
        )
        .is_empty()
    );
}
