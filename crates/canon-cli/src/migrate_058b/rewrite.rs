//! Rewriting a record's references from old paths, keys and digests to new ones.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// Rewrite legacy `checks` pins (`checks`, `pins.checks`, `status.accepted.checks`),
/// legacy `pins.evidence` (`EvidencePin`), `supersedes`, and `pointer` references in a record value.
/// Returns `true` if any field changed.
pub(crate) fn rewrite_references_in_value(
    val: &mut Value,
    path_map: &BTreeMap<String, (String, String)>,
    key_map: &BTreeMap<(String, String), (String, String)>,
    digest_map: &BTreeMap<String, String>,
) -> bool {
    let mut changed = false;

    // 0. `supersedes` digest reference (e.g. `change_state` chain)
    if let Some(old_sup) = val
        .get("supersedes")
        .and_then(Value::as_str)
        .map(str::to_string)
    {
        if let Some(new_sup) = digest_map.get(&old_sup) {
            if *new_sup != old_sup {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("supersedes".to_string(), Value::String(new_sup.clone()));
                    changed = true;
                }
            }
        }
    }

    // 1. Finding `pointer` object (`path`, `digest`, `pointer` JSON pointer)
    if let Some(ptr) = val.get_mut("pointer").and_then(Value::as_object_mut) {
        if let Some(old_path) = ptr.get("path").and_then(Value::as_str).map(str::to_string) {
            if let Some((new_path, new_dig)) = path_map.get(&old_path) {
                if *new_path != old_path {
                    ptr.insert("path".to_string(), Value::String(new_path.clone()));
                    changed = true;
                }
                if ptr.get("digest").and_then(Value::as_str) != Some(new_dig.as_str()) {
                    ptr.insert("digest".to_string(), Value::String(new_dig.clone()));
                    changed = true;
                }
            }
        }
        if let Some(old_dig) = ptr
            .get("digest")
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            if let Some(new_dig) = digest_map.get(&old_dig) {
                if *new_dig != old_dig {
                    ptr.insert("digest".to_string(), Value::String(new_dig.clone()));
                    changed = true;
                }
            }
        }
        if let Some(jp) = ptr
            .get("pointer")
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            if jp == "/verdict" || jp.starts_with("/verdict/") {
                let updated = jp.replacen("/verdict", "/verification", 1);
                ptr.insert("pointer".to_string(), Value::String(updated));
                changed = true;
            }
        }
    }

    // 2. Top-level `checks`, `pins.checks`, `status.accepted.checks`, and legacy `pins.evidence` (`EvidencePin`)
    if let Some(checks) = val.get_mut("checks").and_then(Value::as_array_mut) {
        if rewrite_checks_array(checks, path_map, digest_map) {
            changed = true;
        }
    }
    if let Some(pins) = val.get_mut("pins").and_then(Value::as_object_mut) {
        if let Some(checks) = pins.get_mut("checks").and_then(Value::as_array_mut) {
            if rewrite_checks_array(checks, path_map, digest_map) {
                changed = true;
            }
        }
        if let Some(ev_pins) = pins.get_mut("evidence").and_then(Value::as_array_mut) {
            for item in ev_pins {
                if let Some(eobj) = item.as_object_mut() {
                    if let (Some(old_key), Some(cur_dig)) = (
                        eobj.get("key").and_then(Value::as_str).map(str::to_string),
                        eobj.get("digest")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    ) {
                        let cur_hex = cur_dig.strip_prefix("sha256:").unwrap_or(cur_dig.as_str());
                        let cur_dig8 = &cur_hex[..8.min(cur_hex.len())];
                        let mapped = key_map
                            .get(&(old_key.clone(), cur_dig.clone()))
                            .or_else(|| key_map.get(&(old_key.clone(), cur_dig8.to_string())));
                        if let Some((new_key, new_dig)) = mapped {
                            if *new_key != old_key {
                                eobj.insert("key".to_string(), Value::String(new_key.clone()));
                                changed = true;
                            }
                            let new_hex =
                                new_dig.strip_prefix("sha256:").unwrap_or(new_dig.as_str());
                            let short_dig = &new_hex[..8.min(new_hex.len())];
                            let target_dig = if cur_dig.starts_with("sha256:") {
                                new_dig.as_str()
                            } else {
                                short_dig
                            };
                            if cur_dig != target_dig {
                                eobj.insert(
                                    "digest".to_string(),
                                    Value::String(target_dig.to_string()),
                                );
                                changed = true;
                            }
                        }
                    }
                    if let Some(old_dig) = eobj
                        .get("digest")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                    {
                        if let Some(new_dig) = digest_map.get(&old_dig) {
                            if *new_dig != old_dig {
                                eobj.insert("digest".to_string(), Value::String(new_dig.clone()));
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(accepted) = val
        .get_mut("status")
        .and_then(Value::as_object_mut)
        .and_then(|s| s.get_mut("accepted"))
        .and_then(Value::as_object_mut)
    {
        if let Some(checks) = accepted.get_mut("checks").and_then(Value::as_array_mut) {
            if rewrite_checks_array(checks, path_map, digest_map) {
                changed = true;
            }
        }
    }

    changed
}

fn rewrite_checks_array(
    checks: &mut [Value],
    path_map: &BTreeMap<String, (String, String)>,
    digest_map: &BTreeMap<String, String>,
) -> bool {
    let mut changed = false;
    for item in checks {
        if let Some(cobj) = item.as_object_mut() {
            if let Some(v) = cobj.remove("verdict") {
                cobj.entry("verification".to_string()).or_insert(v);
                changed = true;
            }
            if let Some(old_path) = cobj.get("path").and_then(Value::as_str).map(str::to_string) {
                if let Some((new_path, new_dig)) = path_map.get(&old_path) {
                    if *new_path != old_path {
                        cobj.insert("path".to_string(), Value::String(new_path.clone()));
                        changed = true;
                    }
                    if cobj.get("digest").and_then(Value::as_str) != Some(new_dig.as_str()) {
                        cobj.insert("digest".to_string(), Value::String(new_dig.clone()));
                        changed = true;
                    }
                }
            }
            if let Some(old_dig) = cobj
                .get("digest")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                if let Some(new_dig) = digest_map.get(&old_dig) {
                    if *new_dig != old_dig {
                        cobj.insert("digest".to_string(), Value::String(new_dig.clone()));
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

pub(crate) fn extract_filename_key(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let (key, suffix) = stem.rsplit_once('_')?;
    (suffix.len() == 8 && suffix.chars().all(|c| c.is_ascii_hexdigit()) && !key.is_empty())
        .then(|| key.to_string())
}

/// The path the record planned at `rel` ends the run at, after the renames that followed (Steps 3 and 4).
pub(crate) fn final_rel<'a>(
    path_map: &'a BTreeMap<String, (String, String)>,
    mut rel: &'a str,
) -> &'a str {
    for _ in 0..path_map.len() {
        match path_map.get(rel) {
            Some((next, _)) if next != rel => rel = next,
            _ => break,
        }
    }
    rel
}
