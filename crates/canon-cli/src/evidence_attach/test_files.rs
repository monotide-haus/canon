//! The committed test file a report case points at.

use std::path::{Path, PathBuf};

/// The test file `written` names from the repository root when the commit a server judges holds it
/// ([`crate::git_rev::committed_file`]): its repository-relative path, and where it would lie in a checkout.
pub(crate) fn committed_test_file(repo: &Path, written: &str) -> Option<(String, PathBuf)> {
    let mut names = Vec::new();
    for component in Path::new(written).components() {
        match component {
            std::path::Component::Normal(name) => names.push(name.to_str()?),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    let relative = names.join("/");
    crate::git_rev::committed_file(repo, &relative)
        .ok()
        .flatten()
        .map(|_| (relative.clone(), repo.join(&relative)))
}

/// Resolve a runner-reported candidate file path (`file`, `classname`, `uri`, `filePath`) into a
/// normalized `/`-separated repository-relative path and canonical absolute path ONLY when it
/// points to an existing regular file inside `canonical_repo`. Unresolvable runner metadata
/// returns `None` without failing the bind.
pub(crate) fn resolve_candidate_test_file(
    canonical_repo: &Path,
    report_dir: Option<&Path>,
    raw: &str,
) -> Option<(String, PathBuf)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    if let Some(held) = committed_test_file(canonical_repo, trimmed) {
        return Some(held);
    }
    let given = Path::new(trimmed);
    let candidates: Vec<PathBuf> = if given.is_absolute() {
        vec![given.to_path_buf()]
    } else {
        let mut list = vec![canonical_repo.join(given)];
        if let Some(dir) = report_dir {
            list.push(dir.join(given));
        }
        list
    };
    for candidate in candidates {
        let Ok(canonical) = candidate.canonicalize() else {
            continue;
        };
        if !canonical.starts_with(canonical_repo) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&canonical) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if !crate::served::may_open(canonical_repo, &canonical) {
            continue;
        }
        let Ok(rel) = canonical.strip_prefix(canonical_repo) else {
            continue;
        };
        let normalized = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        if !normalized.is_empty() {
            return Some((normalized, canonical));
        }
    }
    None
}

fn is_generic_case_token(token: &str) -> bool {
    let lower = token.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "test"
            | "tests"
            | "ok"
            | "pass"
            | "passes"
            | "passed"
            | "case"
            | "spec"
            | "works"
            | "should"
            | "basic"
            | "default"
            | "happy"
            | "failure"
            | "error"
            | "valid"
            | "invalid"
    )
}

fn is_specific_leaf(
    candidate: &str,
    scenario_id: Option<&str>,
    underscore_id: Option<&str>,
) -> bool {
    if candidate.len() < 6 || is_generic_case_token(candidate) {
        return false;
    }
    let has_separator = candidate.contains(['_', '-', '.', ' ']);
    let matches_scenario = scenario_id.is_some_and(|s| candidate.contains(s))
        || underscore_id.is_some_and(|s| candidate.contains(s));
    has_separator || matches_scenario
}

/// Select a concrete, specific test target identifier that occurs verbatim in `file_content` at
/// bind time (preventing both false positives on dynamic test names and weak matches on short or
/// generic names like `"ok"` or `"test"`).
pub(crate) fn extract_verified_test_symbol(
    file_content: &str,
    raw_name: &str,
    scenario_id: Option<&str>,
) -> Option<String> {
    let trimmed = raw_name.trim().trim_end_matches("()").trim();
    let leaf = trimmed.rsplit("::").next().map_or(trimmed, str::trim);
    let underscore_id = scenario_id.map(|id| id.replace(['.', '-'], "_"));

    let mut candidates: Vec<String> = Vec::new();
    // 1. Specific leaf case identifier (length >= 6, non-generic, has separator or scenario id).
    if is_specific_leaf(leaf, scenario_id, underscore_id.as_deref()) {
        candidates.push(leaf.to_string());
    }
    // 2. Bound scenario id (`area.surface.nn`) and underscore form (`area_surface_nn`).
    if let Some(sid) = scenario_id.filter(|s| !s.is_empty()) {
        candidates.push(sid.to_string());
    }
    if let Some(uid) = underscore_id.as_deref().filter(|s| !s.is_empty()) {
        candidates.push(uid.to_string());
    }
    // 3. Raw case name when specific enough (length >= 6, not a bare generic token).
    if trimmed.len() >= 6 && !is_generic_case_token(trimmed) {
        candidates.push(trimmed.to_string());
    }

    candidates
        .into_iter()
        .find(|cand| file_content.contains(cand.as_str()))
}
