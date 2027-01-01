//! External and registry directive/part existence verification for `canon works open` and `describe`.
//!
//! Configured via `CANON_DIRECTIVE_VERIFIER` (operator environment override) or `canon.yaml`
//! `directives.verifier`:
//! - `registry`: verifies against `canon directives register` records (`directive_line` with `event = 'registered'`).
//! - `file:<path>`: verifies against a newline-separated allowlist file of directive/part IDs (in-repo only when set in `canon.yaml`).
//! - `http://...` or `https://...`: verifies via HTTP GET (no redirects; `{ref}` -> base directive, `{part}` -> part number,
//!   `{number}` -> full `<base>/<part>` or `<base>`). When `{ref}` is queried for a numbered part, inspects JSON
//!   `parts`/`demands`/`items`/`part_count` (top-level or under `data`/`directive`) to distinguish `DIRECTIVE_NOT_FOUND`
//!   from `DIRECTIVE_PART_NOT_FOUND`.
//! - any other string: local shell command ONLY via `CANON_DIRECTIVE_VERIFIER` in non-served local CLI mode.
//!
//! Only definite absence (`DIRECTIVE_NOT_FOUND` on 404/410 or registry/file miss, and
//! `DIRECTIVE_PART_NOT_FOUND` when the directive exists but `/N` does not) refuses opening.
//! Upstream unavailability (HTTP 401/5xx, timeout, network error, unreadable file, missing part metadata)
//! fails open so work opening is never blocked by a verifier outage, recording the directive in
//! `unverified_directives` and emitting a `DIRECTIVE_UNVERIFIED` warning. Security boundary violations
//! (repo-config HTTP in served mode, command in served/repo mode, `file:` escaping repo root) still refuse.

use std::collections::BTreeSet;
use std::path::Path;

use canon_model::files::canon_yaml::DirectivesSection;

use super::arguments::at;
use super::place::{Place, db_error};
use crate::cli_error::{CliError, refused};

/// Where a configured directive verifier came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DirectiveVerifierSource {
    Env(String),
    RepoConfig(String),
}

/// Outcome of verifying a directive or numbered directive part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DirectiveCheck {
    Exists,
    DirectiveNotFound(String),
    PartNotFound(String),
    /// Upstream verifier did not answer (fail open: record as unverified and warn).
    Unavailable(String),
    /// Security boundary violation (fail closed with `UPSTREAM_UNAVAILABLE`).
    SecurityDenied(String),
}

/// A directive reference that could not be verified because the configured verifier was unavailable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnverifiedDirective {
    pub(crate) field: String,
    pub(crate) number: String,
    pub(crate) reason: String,
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Load `directives.verifier` from `canon.yaml` if present.
fn repo_directive_verifier(repo: &Path) -> Result<Option<String>, CliError> {
    let text = canon_store::eio::read_to_string(repo.join("canon.yaml")).map_err(|e| {
        crate::read_cause::config_error(format!("canon.yaml could not be read: {e}"))
    })?;
    let document = crate::one_answer::parse_config(&text)
        .map_err(|e| crate::read_cause::config_error(format!("canon.yaml is not YAML: {e}")))?;
    let section: Option<DirectivesSection> = document
        .get("directives")
        .map(|section| serde_yaml::from_value(section.clone()))
        .transpose()
        .map_err(|e| {
            crate::read_cause::config_error(format!("canon.yaml `directives:` is malformed: {e}"))
        })?
        .flatten();
    Ok(section
        .and_then(|s| s.verifier)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty()))
}

/// Resolve the active directive verifier source (`CANON_DIRECTIVE_VERIFIER` overrides `canon.yaml`).
pub(crate) fn resolve_source(repo: &Path) -> Result<Option<DirectiveVerifierSource>, CliError> {
    if let Ok(env_val) = std::env::var("CANON_DIRECTIVE_VERIFIER") {
        let trimmed = env_val.trim();
        if !trimmed.is_empty() {
            return Ok(Some(DirectiveVerifierSource::Env(trimmed.to_string())));
        }
    }
    Ok(repo_directive_verifier(repo)?.map(DirectiveVerifierSource::RepoConfig))
}

/// Split a directive target into `(base, Option<part_str>)`.
/// For nested parts (`board/41/2`), `whole_of` returns `board/41` and part `2`.
fn split_part(number: &str) -> (&str, Option<&str>) {
    if let Some(whole) = crate::directives::whole_of(number)
        && let Some(part) = number.strip_prefix(whole).and_then(|s| s.strip_prefix('/'))
    {
        return (whole, Some(part));
    }
    (number, None)
}

/// Collect all registered directive ids from `directive_line` (`event = 'registered'`).
fn registered_directives(place: &Place) -> Result<BTreeSet<String>, CliError> {
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let mut stmt = place
        .db
        .conn()
        .prepare_cached(
            "SELECT repository.name, directive_line.body \
             FROM directive_line \
             JOIN repository ON repository.id = directive_line.repository \
             WHERE directive_line.event = 'registered'",
        )
        .map_err(sql)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(sql)?;
    let mut out = BTreeSet::new();
    for row in rows {
        let (repo, body) = row.map_err(sql)?;
        let readable = place
            .covered
            .iter()
            .find(|held| held.name == repo)
            .is_some_and(|held| held.readable);
        if !readable {
            continue;
        }
        if let Ok(event) = serde_json::from_str::<canon_model::DirectiveEvent>(&body) {
            out.insert(crate::directives::bare(&event.directive).to_string());
        }
    }
    Ok(out)
}

fn check_against_set(entries: &BTreeSet<String>, number: &str, label: &str) -> DirectiveCheck {
    let (base, part) = split_part(number);
    if entries.contains(number) {
        return DirectiveCheck::Exists;
    }
    let Some(part_str) = part else {
        let prefix = format!("{number}/");
        if entries.iter().any(|e| e.starts_with(&prefix)) {
            return DirectiveCheck::Exists;
        }
        return DirectiveCheck::DirectiveNotFound(format!(
            "directive `{number}` was not found in {label}"
        ));
    };
    let prefix = format!("{base}/");
    let base_exists = entries.contains(base) || entries.iter().any(|e| e.starts_with(&prefix));
    if base_exists {
        DirectiveCheck::PartNotFound(format!(
            "directive `{base}` exists in {label}, but part `{part_str}` (`{number}`) does not exist"
        ))
    } else {
        DirectiveCheck::DirectiveNotFound(format!(
            "directive `{base}` (for `{number}`) was not found in {label}"
        ))
    }
}

fn check_file(repo: &Path, list_path: &str, from_env: bool, number: &str) -> DirectiveCheck {
    let trimmed = list_path.trim();
    let path = Path::new(trimmed);
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        repo.join(path)
    };
    let target = if from_env {
        full
    } else {
        let Ok(canon_repo) = std::fs::canonicalize(repo) else {
            return DirectiveCheck::Unavailable(
                "could not resolve repository root for `directives.verifier`".to_string(),
            );
        };
        let escapes_lexically = path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir));
        match std::fs::canonicalize(&full) {
            Ok(canon_target) => {
                if !canon_target.starts_with(&canon_repo) {
                    return DirectiveCheck::SecurityDenied(format!(
                        "repository `directives.verifier` file `{trimmed}` must stay inside the repository root"
                    ));
                }
                canon_target
            }
            Err(_) if escapes_lexically => {
                return DirectiveCheck::SecurityDenied(format!(
                    "repository `directives.verifier` file `{trimmed}` must stay inside the repository root"
                ));
            }
            Err(_) => {
                return DirectiveCheck::Unavailable(format!(
                    "directive verifier file `{trimmed}` could not be resolved inside the repository"
                ));
            }
        }
    };
    let text = match std::fs::read_to_string(&target) {
        Ok(text) => text,
        Err(err) => {
            return DirectiveCheck::Unavailable(format!(
                "directive verifier file `{}` could not be read: {err}",
                target.display()
            ));
        }
    };
    let mut entries = BTreeSet::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((id, count_str)) = line.split_once('=')
            && let Ok(count) = count_str.trim().parse::<usize>()
        {
            let id = id.trim();
            entries.insert(id.to_string());
            for idx in 1..=count {
                entries.insert(format!("{id}/{idx}"));
            }
        } else {
            entries.insert(line.to_string());
        }
    }
    check_against_set(&entries, number, &target.display().to_string())
}

/// Inspect a JSON response body from an HTTP directive endpoint for numbered part membership.
/// Returns `Some(true)` if the part exists, `Some(false)` if parts/demands metadata is present and does NOT
/// contain `part`, or `None` if the JSON carries no part/demand metadata.
fn json_has_part(value: &serde_json::Value, base: &str, part: &str) -> Option<bool> {
    let part_num = part.parse::<usize>().ok()?;
    let full = format!("{base}/{part}");
    let candidates: Vec<&serde_json::Map<String, serde_json::Value>> = [
        value.as_object(),
        value.get("data").and_then(serde_json::Value::as_object),
        value
            .get("directive")
            .and_then(serde_json::Value::as_object),
        value
            .get("data")
            .and_then(|d| d.get("directive"))
            .and_then(serde_json::Value::as_object),
    ]
    .into_iter()
    .flatten()
    .collect();

    for obj in candidates {
        for key in ["parts", "demands", "items"] {
            if let Some(arr) = obj.get(key).and_then(serde_json::Value::as_array) {
                let mut explicit_match = false;
                let mut saw_explicit_key = false;
                for item in arr {
                    if let Some(s) = item.as_str() {
                        saw_explicit_key = true;
                        if s == part || s == full {
                            explicit_match = true;
                        }
                    } else if let Some(n) = item.as_u64() {
                        saw_explicit_key = true;
                        if usize::try_from(n).ok() == Some(part_num) {
                            explicit_match = true;
                        }
                    } else if let Some(m) = item.as_object() {
                        for id_key in ["part", "index", "number", "seq", "id"] {
                            if let Some(v) = m.get(id_key) {
                                if let Some(s) = v.as_str() {
                                    saw_explicit_key = true;
                                    if s == part || s == full {
                                        explicit_match = true;
                                    }
                                } else if let Some(n) = v.as_u64() {
                                    saw_explicit_key = true;
                                    if usize::try_from(n).ok() == Some(part_num) {
                                        explicit_match = true;
                                    }
                                }
                            }
                        }
                    }
                }
                if saw_explicit_key {
                    return Some(explicit_match);
                }
                return Some(part_num >= 1 && part_num <= arr.len());
            }
        }
        for key in [
            "part_count",
            "partCount",
            "parts_count",
            "partsCount",
            "demand_count",
            "demandCount",
        ] {
            if let Some(count) = obj.get(key).and_then(serde_json::Value::as_u64) {
                return Some(part_num >= 1 && (part_num as u64) <= count);
            }
        }
    }
    None
}

fn check_http(spec: &str, from_env: bool, number: &str) -> DirectiveCheck {
    if crate::served::served() && !from_env {
        return DirectiveCheck::SecurityDenied(
            "HTTP `directives.verifier` in `canon.yaml` is disabled in served mode; set `CANON_DIRECTIVE_VERIFIER` on the server or use `registry` / an in-repo `file:` verifier"
                .to_string(),
        );
    }
    let extra_headers = if from_env {
        match crate::workflow::approval_verifier::load_http_verifier_headers(
            "CANON_DIRECTIVE_VERIFIER_HEADERS",
            "CANON_DIRECTIVE_VERIFIER_TOKEN_HEADER",
            "CANON_DIRECTIVE_VERIFIER_TOKEN_FILE",
        ) {
            Ok(headers) => headers,
            Err(err) => return DirectiveCheck::Unavailable(err),
        }
    } else {
        Vec::new()
    };
    let (base, part) = split_part(number);
    let encoded_base = percent_encode(base);
    let encoded_number = percent_encode(number);
    let encoded_part = part.map_or_default(percent_encode);
    let queried_part_directly = spec.contains("{part}") || spec.contains("{number}");
    let url = if spec.contains("{ref}") || queried_part_directly {
        spec.replace("{number}", &encoded_number)
            .replace("{ref}", &encoded_base)
            .replace("{part}", &encoded_part)
    } else {
        let (u, frag) = match spec.split_once('#') {
            Some((b, f)) => (b, Some(f)),
            None => (spec, None),
        };
        let sep = if u.contains('?') { '&' } else { '?' };
        match frag {
            Some(f) => format!("{u}{sep}ref={encoded_base}#{f}"),
            None => format!("{u}{sep}ref={encoded_base}"),
        }
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(5)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let mut req = agent.get(&url);
    for (name, value) in &extra_headers {
        req = req.header(name, value);
    }
    match req.call() {
        Ok(mut resp) => match resp.status().as_u16() {
            200..=299 => {
                let body = resp.body_mut().read_to_string().unwrap_or_default();
                let json = match serde_json::from_str::<serde_json::Value>(&body) {
                    Ok(json) => json,
                    Err(err) => {
                        return DirectiveCheck::Unavailable(format!(
                            "external directive verifier returned non-JSON HTTP {} body for `{number}`: {err}",
                            resp.status().as_u16()
                        ));
                    }
                };
                let Some(part_str) = part else {
                    return DirectiveCheck::Exists;
                };
                match json_has_part(&json, base, part_str) {
                    Some(true) => DirectiveCheck::Exists,
                    Some(false) => DirectiveCheck::PartNotFound(format!(
                        "directive `{base}` exists, but part `{part_str}` (`{number}`) does not exist"
                    )),
                    None if queried_part_directly => DirectiveCheck::Exists,
                    None => DirectiveCheck::Unavailable(format!(
                        "external directive verifier response for `{base}` did not include part information needed to verify `{number}`"
                    )),
                }
            }
            404 | 410 => {
                if queried_part_directly && part.is_some() {
                    DirectiveCheck::PartNotFound(format!(
                        "external directive verifier returned HTTP {} for `{number}`",
                        resp.status().as_u16()
                    ))
                } else {
                    DirectiveCheck::DirectiveNotFound(format!(
                        "external directive verifier returned HTTP {} for directive `{base}`",
                        resp.status().as_u16()
                    ))
                }
            }
            code => DirectiveCheck::Unavailable(format!(
                "external directive verifier returned HTTP {code} for `{number}`"
            )),
        },
        Err(err) => DirectiveCheck::Unavailable(format!(
            "external directive verifier request failed for `{number}`: {err}"
        )),
    }
}

fn check_command(repo: &Path, spec: &str, from_env: bool, number: &str) -> DirectiveCheck {
    if crate::served::served() || !from_env {
        return DirectiveCheck::SecurityDenied(
            "command-based directive verifier is only allowed via `CANON_DIRECTIVE_VERIFIER` in local CLI mode; use `registry`, `http(s)://`, or an in-repo `file:` verifier"
                .to_string(),
        );
    }
    let (base, part) = split_part(number);
    match std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("{spec} \"$1\" \"$2\" \"$3\""))
        .arg("--")
        .arg(number)
        .arg(base)
        .arg(part.unwrap_or(""))
        .current_dir(repo)
        .output()
    {
        Ok(out) if out.status.success() => DirectiveCheck::Exists,
        Ok(out) => {
            let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let msg = if detail.is_empty() {
                format!("external directive verifier rejected `{number}`")
            } else {
                format!("external directive verifier rejected `{number}`: {detail}")
            };
            match out.status.code() {
                Some(3) if part.is_some() => DirectiveCheck::PartNotFound(msg),
                Some(1) if part.is_some() && detail.to_ascii_lowercase().contains("part") => {
                    DirectiveCheck::PartNotFound(msg)
                }
                Some(1) => DirectiveCheck::DirectiveNotFound(msg),
                _ => DirectiveCheck::Unavailable(msg),
            }
        }
        Err(err) => DirectiveCheck::Unavailable(format!(
            "failed to invoke directive verifier for `{number}`: {err}"
        )),
    }
}

/// Verify each `(field, directive_number)` against the configured verifier, if any.
///
/// Refuses only on definite absence (`DIRECTIVE_NOT_FOUND` / `DIRECTIVE_PART_NOT_FOUND`) or
/// security boundary violations (`UPSTREAM_UNAVAILABLE`). Returns directives whose verifier
/// could not answer so the caller can record them as unverified and warn without blocking work opening.
pub(crate) fn verify_directives(
    place: &Place,
    targets: &[(&str, &str)],
) -> Result<Vec<UnverifiedDirective>, CliError> {
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let Some(source) = resolve_source(&place.repo)? else {
        return Ok(Vec::new());
    };
    let (spec, from_env) = match &source {
        DirectiveVerifierSource::Env(s) => (s.as_str(), true),
        DirectiveVerifierSource::RepoConfig(s) => (s.as_str(), false),
    };
    let registry_cache = if spec == "registry" {
        Some(registered_directives(place)?)
    } else {
        None
    };

    let mut unverified = Vec::new();
    for &(field, number) in targets {
        let outcome = if let Some(entries) = &registry_cache {
            check_against_set(entries, number, "the repository directive registry")
        } else if let Some(list_path) = spec.strip_prefix("file:") {
            check_file(&place.repo, list_path, from_env, number)
        } else if spec.starts_with("http://") || spec.starts_with("https://") {
            check_http(spec, from_env, number)
        } else {
            check_command(&place.repo, spec, from_env, number)
        };

        match outcome {
            DirectiveCheck::Exists => {}
            DirectiveCheck::DirectiveNotFound(why) => {
                return Err(at(refused("DIRECTIVE_NOT_FOUND", why), field).hint(
                    atip::Hint::text(
                        "pass an existing directive id recognized by the directive registry or verifier",
                    ),
                ));
            }
            DirectiveCheck::PartNotFound(why) => {
                return Err(at(refused("DIRECTIVE_PART_NOT_FOUND", why), field).hint(
                    atip::Hint::text(
                        "check the directive's valid part numbers and pass an existing `<id>/<part>`",
                    ),
                ));
            }
            DirectiveCheck::SecurityDenied(why) => {
                return Err(at(refused("UPSTREAM_UNAVAILABLE", why), field).hint(
                    atip::Hint::text(
                        "check `directives.verifier` / `CANON_DIRECTIVE_VERIFIER` configuration and retry",
                    ),
                ));
            }
            DirectiveCheck::Unavailable(why) => {
                unverified.push(UnverifiedDirective {
                    field: field.to_string(),
                    number: number.to_string(),
                    reason: why,
                });
            }
        }
    }
    Ok(unverified)
}

/// Emit `DIRECTIVE_UNVERIFIED` warnings for directives whose verifier could not answer.
pub(crate) fn warn_unverified_directives(unverified: &[UnverifiedDirective]) {
    let mut seen = BTreeSet::new();
    for item in unverified {
        if !seen.insert(item.number.as_str()) {
            continue;
        }
        crate::json_out::warn_at(
            "DIRECTIVE_UNVERIFIED",
            Some(item.field.as_str()),
            format!(
                "directive `{}` could not be verified ({}); work opened with directive marked unverified",
                item.number, item.reason
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn json_has_part_detects_demands_and_counts() {
        let by_demands = json!({
            "id": "dir_abc",
            "demands": [
                {"index": 1, "text": "first"},
                {"index": 2, "text": "second"}
            ]
        });
        assert_eq!(json_has_part(&by_demands, "dir_abc", "1"), Some(true));
        assert_eq!(json_has_part(&by_demands, "dir_abc", "2"), Some(true));
        assert_eq!(json_has_part(&by_demands, "dir_abc", "97"), Some(false));

        let by_count = json!({ "data": { "partCount": 3 } });
        assert_eq!(json_has_part(&by_count, "dir_abc", "3"), Some(true));
        assert_eq!(json_has_part(&by_count, "dir_abc", "4"), Some(false));

        let by_str_ids = json!({ "parts": [{ "id": "dir_abc/10" }, { "id": "dir_abc/20" }] });
        assert_eq!(json_has_part(&by_str_ids, "dir_abc", "1"), Some(false));
        assert_eq!(json_has_part(&by_str_ids, "dir_abc", "2"), Some(false));
        assert_eq!(json_has_part(&by_str_ids, "dir_abc", "10"), Some(true));

        let no_meta = json!({ "id": "dir_abc" });
        assert_eq!(json_has_part(&no_meta, "dir_abc", "2"), None);
    }

    #[test]
    fn set_check_distinguishes_missing_directive_from_missing_part() {
        let entries: BTreeSet<String> = ["dir_abc/1", "dir_abc/2"]
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            check_against_set(&entries, "dir_abc/2", "test"),
            DirectiveCheck::Exists
        );
        assert!(matches!(
            check_against_set(&entries, "dir_abc/97", "test"),
            DirectiveCheck::PartNotFound(_)
        ));
        assert!(matches!(
            check_against_set(&entries, "dir_unknown/1", "test"),
            DirectiveCheck::DirectiveNotFound(_)
        ));
    }
}
