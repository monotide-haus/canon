//! The paths canon writes, and telling a formatter's rewrite from a changed file.

use canon_model::paths;
use std::path::Path;

use super::manifest::INSTALL_LOCK_FILE;
use super::provider::Provider;

/// `<dir>/**`, the glob for everything under a canon directory constant.
fn dir_glob(dir: &str) -> String {
    format!("{}/**", dir.trim_end_matches('/'))
}

/// The ignore entry for `provider`'s projection: `<root>/skills/canon/**`.
pub fn projection_glob(provider: Provider) -> String {
    dir_glob(&format!("{}/skills/canon", provider.descriptor().root))
}

/// The paths canon writes in a repo, as globs for a formatter's or
/// linter's ignore list (0.18, #25): the projection of each of
/// `providers`, then every machine-written path under `.canon/`, sorted.
/// A formatter that rewrites any of them makes canon read drift (a
/// projection against its install lock, a ledger record against its
/// digest-named file). Derived from `canon_model::paths` and this
/// module's own constants, never typed out a second time. Paths people
/// write by hand are left out so linters still see them:
/// `.canon/specs/`, `.canon/policy.yaml` and `.canon/changes/`.
pub fn owned_path_globs(providers: &[Provider]) -> Vec<String> {
    let artifacts_dir = Path::new(paths::ARTIFACTS_SHA256_DIR)
        .parent()
        .and_then(Path::to_str)
        .unwrap_or(paths::ARTIFACTS_SHA256_DIR);
    let lock_dir = Path::new(INSTALL_LOCK_FILE)
        .parent()
        .and_then(Path::to_str)
        .unwrap_or(INSTALL_LOCK_FILE);
    let dirs = [
        paths::LEDGER_DIR,
        artifacts_dir,
        paths::LEARN_DIR,
        paths::STRATEGIES_DIR,
        paths::VOCAB_DIR,
        paths::PLUGINS_DIR,
        paths::INGEST_DIR,
        paths::MIGRATE_BACKUP_DIR,
        paths::DASHBOARD_SNAPSHOT_DIR,
        paths::AUDIT_GITIGNORE,
        lock_dir,
    ];
    let files = [
        paths::PROGRESS_DB_GITIGNORE,
        paths::WORKS_DB_GITIGNORE,
        paths::POLICY_APPROVAL_FILE,
        paths::REPORT_FILE,
        paths::PRE_COMMIT_SCRIPT,
        paths::SCENARIO_INDEX_LOCK_FILE,
        paths::ARTIFACT_STORE_LOCK_FILE,
        paths::REPO_WRITE_LOCK_FILE,
    ];
    let mut canon: Vec<String> = dirs
        .into_iter()
        .map(dir_glob)
        .chain(files.into_iter().map(str::to_string))
        .collect();
    canon.sort();
    canon.dedup();
    providers
        .iter()
        .map(|provider| projection_glob(*provider))
        .chain(canon)
        .collect()
}

/// The lines `canon skills-install` and `canon skills-doctor` print for
/// [`owned_path_globs`]: one header, then one indented glob per line.
pub fn owned_paths_lines(providers: &[Provider]) -> Vec<String> {
    let mut lines = vec![
        "owned-paths: canon writes these; exclude them from formatters and linters:".to_string(),
    ];
    lines.extend(
        owned_path_globs(providers)
            .into_iter()
            .map(|glob| format!("  {glob}")),
    );
    lines
}

/// Whether `actual` holds the same content as `expected` once what a
/// formatter changes is set aside (0.18, #25): a JSON file parses to
/// the same value; any other file matches after [`format_insensitive`].
/// `false` when the bytes are identical (that is not a rewrite) or
/// either side is not UTF-8.
pub(crate) fn formatter_rewrote(relative: &Path, actual: &[u8], expected: &[u8]) -> bool {
    if actual == expected {
        return false;
    }
    if relative.extension().is_some_and(|ext| ext == "json") {
        return match (
            serde_json::from_slice::<serde_json::Value>(actual),
            serde_json::from_slice::<serde_json::Value>(expected),
        ) {
            (Ok(a), Ok(e)) => a == e,
            _ => false,
        };
    }
    let markdown = relative.extension().is_some_and(|ext| ext == "md");
    match (std::str::from_utf8(actual), std::str::from_utf8(expected)) {
        (Ok(a), Ok(e)) => format_insensitive(a, markdown) == format_insensitive(e, markdown),
        _ => false,
    }
}

/// `text` with only what a prettier-family formatter rewrites set aside,
/// every token boundary kept: CRLF as LF, trailing whitespace per line,
/// a run of blank lines as one, and blank lines at either end. In
/// `markdown` also: a `*`/`+` list marker as `-`, `_` emphasis as `*`,
/// and table-cell padding. Whitespace between tokens and backslashes are
/// never dropped, and a fenced code block is kept verbatim, so a changed
/// command never reads as a rewrite.
fn format_insensitive(text: &str, markdown: bool) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut fence: Option<&str> = None;
    for raw in text.lines() {
        let opener = ["```", "~~~"]
            .into_iter()
            .find(|mark| raw.trim_start().starts_with(mark));
        if markdown {
            if let Some(mark) = fence {
                lines.push(raw.to_string());
                if raw.trim().starts_with(mark) {
                    fence = None;
                }
                continue;
            }
            if opener.is_some() {
                fence = opener;
                lines.push(raw.trim_end().to_string());
                continue;
            }
        }
        let line = raw.trim_end();
        if line.is_empty() {
            if lines.last().is_some_and(|last| !last.is_empty()) {
                lines.push(String::new());
            }
            continue;
        }
        lines.push(if markdown {
            markdown_line(line)
        } else {
            line.to_string()
        });
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

/// One markdown line outside a code fence, with its list marker, `_`
/// emphasis and table padding normalized (see [`format_insensitive`]).
fn markdown_line(line: &str) -> String {
    let indent = &line[..line.len() - line.trim_start().len()];
    let body = line.trim_start();
    if body.starts_with('|') {
        let cells: Vec<String> = body
            .split('|')
            .map(|cell| {
                let cell = cell.trim();
                let rule = cell.trim_matches(':');
                if !rule.is_empty() && rule.chars().all(|ch| ch == '-') {
                    format!(
                        "{}---{}",
                        if cell.starts_with(':') { ":" } else { "" },
                        if cell.ends_with(':') { ":" } else { "" }
                    )
                } else {
                    emphasis_as_asterisks(cell)
                }
            })
            .collect();
        return format!("{indent}{}", cells.join("|"));
    }
    let body = match body.strip_prefix("* ").or_else(|| body.strip_prefix("+ ")) {
        Some(rest) => format!("- {rest}"),
        None => body.to_string(),
    };
    format!("{indent}{}", emphasis_as_asterisks(&body))
}

/// `_` as `*` where it can delimit emphasis: outside inline code, and
/// not between two word characters (`snake_case` stays).
fn emphasis_as_asterisks(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_code = false;
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '`' {
            in_code = !in_code;
        }
        let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
        let intraword = word(i.checked_sub(1).and_then(|j| chars.get(j))) && word(chars.get(i + 1));
        out.push(if ch == '_' && !in_code && !intraword {
            '*'
        } else {
            ch
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// skills.install.57/58: what a prettier-family formatter changes
    /// reads as a rewrite; a changed word, line or JSON value is drift.
    #[test]
    fn formatter_rewrites_are_told_apart_from_content_changes() {
        let md = Path::new("reference/topic.md");
        let source = "# Topic\n\nA *role* is a rung of `snake_case`.\n\n* one\n* two\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```sh\nrm -rf a b\n```\n";
        let formatted = "# Topic  \r\n\r\n\r\nA _role_ is a rung of `snake_case`.\r\n\r\n- one\r\n- two\r\n\r\n| a   | b   |\r\n| --- | --- |\r\n| 1   | 2   |\r\n\r\n```sh\r\nrm -rf a b\r\n```\r\n\r\n";
        assert!(formatter_rewrote(
            md,
            formatted.as_bytes(),
            source.as_bytes()
        ));
        assert!(
            !formatter_rewrote(md, source.as_bytes(), source.as_bytes()),
            "identical bytes are no rewrite"
        );
        assert!(!formatter_rewrote(
            md,
            source.replace("rung", "tier").as_bytes(),
            source.as_bytes()
        ));
        assert!(!formatter_rewrote(
            md,
            source.replace("* two\n", "").as_bytes(),
            source.as_bytes()
        ));
        assert!(
            !formatter_rewrote(
                md,
                source.replace("a rung", "arung").as_bytes(),
                source.as_bytes()
            ),
            "inner whitespace is a token boundary"
        );
        assert!(
            !formatter_rewrote(
                md,
                source.replace("snake_case", "snake*case").as_bytes(),
                source.as_bytes()
            ),
            "an intraword _ is not emphasis"
        );
        assert!(
            !formatter_rewrote(
                md,
                source.replace("rm -rf a b", "rm -rf  a b").as_bytes(),
                source.as_bytes()
            ),
            "a code fence is verbatim"
        );
        assert!(
            !formatter_rewrote(md, &[0xff, 0xfe], source.as_bytes()),
            "non-UTF-8 is never a rewrite"
        );

        let sh = Path::new("scripts/hook.sh");
        let script = "#!/bin/sh\nrm -rf a b\nexec canon \\\n  status\n";
        assert!(formatter_rewrote(
            sh,
            b"#!/bin/sh  \r\nrm -rf a b\r\nexec canon \\\r\n  status\r\n\r\n",
            script.as_bytes()
        ));
        assert!(!formatter_rewrote(
            sh,
            script.replace("a b", "ab").as_bytes(),
            script.as_bytes()
        ));
        assert!(
            !formatter_rewrote(
                sh,
                script.replace("\\\n  status", "status").as_bytes(),
                script.as_bytes()
            ),
            "a joined continuation is drift"
        );

        let json = Path::new("reference/data.json");
        assert!(formatter_rewrote(
            json,
            b"{\n  \"b\": 1,\n  \"a\": [1, 2]\n}\n",
            br#"{"a":[1,2],"b":1}"#
        ));
        assert!(!formatter_rewrote(
            json,
            br#"{"a":[2,1],"b":1}"#,
            br#"{"a":[1,2],"b":1}"#
        ));
    }

    #[test]
    fn owned_path_globs_lead_with_the_selected_projections() {
        let globs = owned_path_globs(&[Provider::Claude, Provider::Pi]);
        assert_eq!(
            &globs[..2],
            [
                ".claude/skills/canon/**".to_string(),
                ".pi/skills/canon/**".to_string()
            ]
        );
        for expected in [
            ".canon/ledger/**",
            ".canon/artifacts/**",
            ".canon/skills/**",
            ".canon/progress.db*",
        ] {
            assert!(
                globs.iter().any(|glob| glob == expected),
                "{expected} missing from {globs:?}"
            );
        }
        let canon = &globs[2..];
        assert!(
            canon.windows(2).all(|pair| pair[0] < pair[1]),
            "sorted, without duplicates: {canon:?}"
        );
    }
}
