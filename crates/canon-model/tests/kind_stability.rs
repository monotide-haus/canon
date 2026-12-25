//! F4 kind stability guard: walks every release tag (`v*`) reachable from HEAD,
//! reads each release's `kinds.json` (or `schemas/*.schema.json` for releases
//! before `kinds.json` existed, such as `v0.57.0`), and verifies that every kind
//! that was ever `stable` stays structurally compatible in both directions unless
//! `kinds.json` names a fresh owner `decision` never recorded by an earlier release.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use canon_model::kind_registry::{
    build_registry, check_schema_compatibility, KindRegistry, KindStabilityState,
};
use canon_model::schema_export::pretty_schemas;
use serde_json::Value;

fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .current_dir(repo)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn repo_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

/// Every reachable `v*` tag ordered oldest-to-newest by version sort.
fn reachable_release_tags(repo: &Path) -> Vec<String> {
    let Some(out) = git(
        repo,
        &[
            "tag",
            "--merged",
            "HEAD",
            "--sort=v:refname",
            "--list",
            "v*",
        ],
    ) else {
        return Vec::new();
    };
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToString::to_string)
        .collect()
}

struct ReleaseSnapshot {
    tag: String,
    stable_kinds: BTreeSet<String>,
    schemas: BTreeMap<String, Value>,
    decisions: BTreeMap<String, String>,
    /// The kinds the release published as withdrawn.
    withdrawn: BTreeSet<String>,
}

fn load_release(repo: &Path, tag: &str) -> Option<ReleaseSnapshot> {
    // Prefer `kinds.json` when the tag published one.
    if let Some(kinds_raw) = git(
        repo,
        &[
            "show",
            &format!("{tag}:crates/canon-model/schemas/kinds.json"),
        ],
    ) {
        let reg: KindRegistry = serde_json::from_str(&kinds_raw).ok()?;
        let mut stable_kinds = BTreeSet::new();
        let mut schemas = BTreeMap::new();
        let mut decisions = BTreeMap::new();
        let mut withdrawn = BTreeSet::new();
        for entry in reg.kinds {
            if entry.state == KindStabilityState::Stable {
                stable_kinds.insert(entry.id.clone());
            }
            if entry.state == KindStabilityState::Withdrawn {
                withdrawn.insert(entry.id.clone());
            }
            if let Some(d) = entry.decision {
                decisions.insert(entry.id.clone(), d);
            }
            if let Some(schema_ref) = entry.schema {
                if let Some(raw) = git(repo, &["show", &format!("{tag}:{}", schema_ref.path)]) {
                    if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                        schemas.insert(entry.id, val);
                    }
                }
            }
        }
        return Some(ReleaseSnapshot {
            tag: tag.to_string(),
            stable_kinds,
            schemas,
            decisions,
            withdrawn,
        });
    }

    // Pre-0.58a releases (e.g. v0.57.0) had no `kinds.json`: read closed-kind `schemas/<id>.schema.json`.
    let tree = git(
        repo,
        &["ls-tree", "--name-only", tag, "crates/canon-model/schemas/"],
    )?;
    let mut stable_kinds = BTreeSet::new();
    let mut schemas = BTreeMap::new();
    let file_schema_names: BTreeSet<&str> = [
        "approval-relay.schema.json",
        "brief.schema.json",
        "canon-yaml.schema.json",
        "policy-approval.schema.json",
        "policy-yaml.schema.json",
        "scale.schema.json",
        "workflow.schema.json",
    ]
    .into_iter()
    .collect();

    for path in tree.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Some(fname) = path.rsplit('/').next() else {
            continue;
        };
        if !fname.ends_with(".schema.json")
            || fname.starts_with("family-")
            || file_schema_names.contains(fname)
        {
            continue;
        }
        let id = fname.trim_end_matches(".schema.json").to_string();
        if let Some(raw) = git(repo, &["show", &format!("{tag}:{path}")]) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                stable_kinds.insert(id.clone());
                schemas.insert(id, val);
            }
        }
    }
    if schemas.is_empty() {
        return None;
    }
    Some(ReleaseSnapshot {
        tag: tag.to_string(),
        stable_kinds,
        schemas,
        decisions: BTreeMap::new(),
        withdrawn: BTreeSet::new(),
    })
}

fn check_registry_against_releases(
    releases: &[ReleaseSnapshot],
    current_reg: &KindRegistry,
    current_schemas: &BTreeMap<String, Value>,
) -> Vec<String> {
    let mut ever_stable: BTreeSet<String> = BTreeSet::new();
    let mut latest_baseline: BTreeMap<String, (&str, &Value)> = BTreeMap::new();
    let mut prior_decisions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    // Withdrawn by a release after the last one that had the kind: the decision was made then, and staying away needs no other.
    let mut gone: BTreeSet<&str> = BTreeSet::new();

    for rel in releases {
        for id in &rel.stable_kinds {
            ever_stable.insert(id.clone());
        }
        for (id, schema) in &rel.schemas {
            latest_baseline.insert(id.clone(), (rel.tag.as_str(), schema));
            gone.remove(id.as_str());
        }
        gone.extend(rel.withdrawn.iter().map(String::as_str));
        for (id, dec) in &rel.decisions {
            prior_decisions
                .entry(id.clone())
                .or_default()
                .insert(dec.clone());
        }
    }

    let current_entries: BTreeMap<&str, _> = current_reg
        .kinds
        .iter()
        .map(|e| (e.id.as_str(), e))
        .collect();

    let mut errors = Vec::new();
    for id in ever_stable {
        // Skip historical retired kinds already recorded as withdrawn without a schema in pre-0.57 tags.
        if matches!(id.as_str(), "session" | "event") {
            continue;
        }
        let Some((base_tag, base_schema)) = latest_baseline.get(&id) else {
            continue;
        };
        let entry = current_entries.get(id.as_str());
        let cand_schema = current_schemas.get(&id);
        let used_decisions = prior_decisions.get(&id);
        if gone.contains(id.as_str())
            && cand_schema.is_none()
            && entry.is_some_and(|e| e.state == KindStabilityState::Withdrawn)
        {
            continue;
        }

        let incompatibility = match (entry, cand_schema) {
            (None, _) | (_, None) => vec![format!(
                "protected stable kind `{id}` (baseline {base_tag}) was removed"
            )],
            (Some(_), Some(cand)) => check_schema_compatibility(base_schema, cand),
        };

        if !incompatibility.is_empty() {
            let current_decision = entry.and_then(|e| e.decision.as_deref());
            let has_fresh_decision = match current_decision {
                Some(d) if !d.trim().is_empty() => {
                    used_decisions.is_none_or(|prior| !prior.contains(d))
                }
                _ => false,
            };
            if !has_fresh_decision {
                errors.push(format!(
                    "kind `{id}` has incompatible schema change against {base_tag} without a fresh owner decision (decision={current_decision:?}): {}",
                    incompatibility.join("; ")
                ));
            }
        }
    }
    errors
}

#[test]
fn kind_stability_guard_against_reachable_release_tags() {
    let repo = repo_root();
    let tags = reachable_release_tags(&repo);
    if tags.is_empty() {
        // Shallow clone without release tags: verify synthetic guard paths below instead.
        return;
    }
    // Walk every reachable `v*` tag that published `kinds.json`, plus the latest pre-registry
    // release tag (`v0.57.0`) as the baseline before `kinds.json` existed (F4).
    let mut registry_tags: Vec<&str> = Vec::new();
    let mut latest_pre_registry: Option<&str> = None;
    for tag in &tags {
        if git(
            &repo,
            &[
                "cat-file",
                "-e",
                &format!("{tag}:crates/canon-model/schemas/kinds.json"),
            ],
        )
        .is_some()
        {
            registry_tags.push(tag.as_str());
        } else if git(
            &repo,
            &[
                "cat-file",
                "-e",
                &format!("{tag}:crates/canon-model/schemas"),
            ],
        )
        .is_some()
        {
            latest_pre_registry = Some(tag.as_str());
        }
    }
    let mut selected: Vec<&str> = Vec::new();
    if let Some(pre) = latest_pre_registry {
        selected.push(pre);
    }
    selected.extend(registry_tags);
    let releases: Vec<ReleaseSnapshot> = selected
        .into_iter()
        .filter_map(|tag| load_release(&repo, tag))
        .collect();
    if releases.is_empty() {
        return;
    }

    let current_reg = build_registry();
    let current_schemas: BTreeMap<String, Value> = pretty_schemas()
        .into_iter()
        .map(|(fname, raw)| {
            let id = fname.trim_end_matches(".schema.json").to_string();
            let val: Value = serde_json::from_str(&raw).expect("valid schema json");
            (id, val)
        })
        .collect();

    let errors = check_registry_against_releases(&releases, &current_reg, &current_schemas);
    assert!(
        errors.is_empty(),
        "kind stability violations:\n{}",
        errors.join("\n")
    );
}

#[test]
fn kind_stability_guard_refuses_reused_decision_and_removal() {
    use serde_json::json;

    let base_schema = json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["review"] },
            "note": { "type": "string" }
        },
        "required": ["kind"]
    });
    let rel = ReleaseSnapshot {
        tag: "v0.58.0".to_string(),
        stable_kinds: ["review".to_string()].into_iter().collect(),
        schemas: [("review".to_string(), base_schema)].into_iter().collect(),
        decisions: [("review".to_string(), "pr:262".to_string())]
            .into_iter()
            .collect(),
        withdrawn: BTreeSet::new(),
    };

    // Reusing `pr:262` when making `note` required must fail.
    let mut reg = build_registry();
    for entry in &mut reg.kinds {
        if entry.id == "review" {
            entry.decision = Some("pr:262".to_string());
        }
    }
    let mut schemas = BTreeMap::new();
    schemas.insert(
        "review".to_string(),
        json!({
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": ["review"] },
                "note": { "type": "string" }
            },
            "required": ["kind", "note"]
        }),
    );
    let errs = check_registry_against_releases(&[rel], &reg, &schemas);
    assert!(
        !errs.is_empty(),
        "reused decision must fail on incompatible change"
    );

    // Giving a fresh decision clears it.
    for entry in &mut reg.kinds {
        if entry.id == "review" {
            entry.decision = Some("pr:999".to_string());
        }
    }
    let rel2 = ReleaseSnapshot {
        tag: "v0.58.0".to_string(),
        stable_kinds: ["review".to_string()].into_iter().collect(),
        schemas: [(
            "review".to_string(),
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["review"] },
                    "note": { "type": "string" }
                },
                "required": ["kind"]
            }),
        )]
        .into_iter()
        .collect(),
        decisions: [("review".to_string(), "pr:262".to_string())]
            .into_iter()
            .collect(),
        withdrawn: BTreeSet::new(),
    };
    let errs_fresh = check_registry_against_releases(&[rel2], &reg, &schemas);
    assert!(
        errs_fresh.is_empty(),
        "fresh decision should pass: {errs_fresh:?}"
    );

    // Removing a protected kind without a fresh decision must fail.
    let rel3 = ReleaseSnapshot {
        tag: "v0.58.0".to_string(),
        stable_kinds: ["review".to_string()].into_iter().collect(),
        schemas: [(
            "review".to_string(),
            json!({
                "type": "object",
                "properties": { "kind": { "type": "string" } },
                "required": ["kind"]
            }),
        )]
        .into_iter()
        .collect(),
        decisions: BTreeMap::new(),
        withdrawn: BTreeSet::new(),
    };
    reg.kinds.retain(|e| e.id != "review");
    let errs_removed = check_registry_against_releases(&[rel3], &reg, &BTreeMap::new());
    assert!(
        !errs_removed.is_empty(),
        "removing a protected kind must fail"
    );
}

#[test]
fn kind_stability_guard_asks_once_for_a_withdrawal_that_was_released() {
    use serde_json::json;

    let id = "handoff".to_string();
    let decision = "pr:300".to_string();
    let shape = |required: &[&str]| {
        json!({
            "type": "object",
            "properties": { "kind": { "type": "string" }, "note": { "type": "string" } },
            "required": required
        })
    };
    let had_it = ReleaseSnapshot {
        tag: "v0.63.1".to_string(),
        stable_kinds: BTreeSet::from([id.clone()]),
        schemas: BTreeMap::from([(id.clone(), shape(&["kind"]))]),
        decisions: BTreeMap::new(),
        withdrawn: BTreeSet::new(),
    };
    let withdrew_it = ReleaseSnapshot {
        tag: "v0.64.0".to_string(),
        stable_kinds: BTreeSet::new(),
        schemas: BTreeMap::new(),
        decisions: BTreeMap::from([(id.clone(), decision.clone())]),
        withdrawn: BTreeSet::from([id.clone()]),
    };
    let mut reg = build_registry();
    let entry = reg.kinds.iter_mut().find(|e| e.id == id).unwrap();
    assert_eq!(entry.state, KindStabilityState::Withdrawn);
    entry.decision = Some(decision);
    let releases = [had_it, withdrew_it];
    let errors = check_registry_against_releases(&releases, &reg, &BTreeMap::new());
    assert!(errors.is_empty(), "{errors:?}");

    // The kind comes back with another shape: the decision to withdraw it does not cover that.
    let entry = reg.kinds.iter_mut().find(|e| e.id == id).unwrap();
    entry.state = KindStabilityState::Stable;
    let back = BTreeMap::from([(id, shape(&["kind", "note"]))]);
    let errors = check_registry_against_releases(&releases, &reg, &back);
    assert_eq!(errors.len(), 1, "{errors:?}");
}
