//! What `spec/roadmap.json` says of each milestone, as far as its state is computed from it, plus cross-repository
//! dependency, unified DAG cycle, and required-field checks shared by `canon roadmap check`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use canon_model::files::canon_yaml::RoadmapSection;
use serde::Deserialize;
use serde_json::Value;

use super::membership::Roadmaps;
use super::{is_slug, milestones, schema_violation, RoadmapUnchecked, RoadmapViolation};
use crate::works::compare::is_repository;
use crate::works::place::Place;
use crate::works::stops::open_block_edges;

/// One milestone.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Milestone {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) order: u64,
    #[serde(default)]
    pub(crate) target: Option<String>,
    #[serde(default)]
    pub(crate) owner: Option<String>,
    #[serde(default)]
    pub(crate) depends_on: Vec<String>,
    #[serde(default)]
    pub(crate) links: Links,
    /// The documents that explain it. Held as written: no state reads them, so none is refused here.
    #[serde(default)]
    pub(crate) design: serde_json::Value,
}

/// What a milestone names. A member that is absent or empty names nothing.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Links {
    /// `<source>#<item>`, or `<owner/name>:<source>#<item>` for one of another repository.
    #[serde(default)]
    pub(crate) items: Vec<String>,
    #[serde(default)]
    pub(crate) works: Vec<String>,
    /// The hand-over chains of another tool; one that is a former id of an imported work is that work.
    #[serde(default)]
    pub(crate) chains: Vec<String>,
    /// Subjects.
    #[serde(default)]
    pub(crate) canon: Vec<String>,
    #[serde(default)]
    pub(crate) changes: Vec<String>,
    pub(crate) release: Option<Release>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Release {
    pub(crate) tag_prefix: String,
    pub(crate) version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    schema_version: u64,
    milestones: Vec<Milestone>,
}

/// The milestones of the document `text`, by their `order`.
///
/// # Errors
/// Why `text` is no roadmap of schema version 2.
pub(crate) fn parse(text: &str) -> Result<Vec<Milestone>, String> {
    let document: Document = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if document.schema_version != 2 {
        return Err(format!(
            "`schemaVersion` is {}, and canon reads 2",
            document.schema_version
        ));
    }
    let mut milestones = document.milestones;
    milestones.sort_by(|one, other| (one.order, &one.id).cmp(&(other.order, &other.id)));
    Ok(milestones)
}

/// Whether `s` is a valid `dependsOn` reference: either a local milestone slug (`<slug>`) or a cross-repository
/// milestone reference (`<owner/name>:<slug>`).
pub(crate) fn is_depends_on_ref(s: &str) -> bool {
    match s.split_once(':') {
        Some((repo, mid)) => is_repository(repo) && is_slug(mid),
        None => is_slug(s),
    }
}

/// Validate local and cross-repository `dependsOn` references.
///
/// Local references must match `seen_ids`; cross-repository references `<owner/name>:<milestone-id>` are checked
/// against covered readable repositories and recorded in `not_checked` when the target repository is not readable here.
pub(crate) fn check_cross_repo_deps(
    repo: &Path,
    rel_label: &str,
    deps_map: &BTreeMap<String, Vec<String>>,
    seen_ids: &BTreeSet<String>,
    violations: &mut Vec<RoadmapViolation>,
    not_checked: &mut Vec<RoadmapUnchecked>,
) {
    let has_cross = deps_map.values().flatten().any(|dep| dep.contains(':'));
    let place = if has_cross {
        Place::enter_without_items(repo, None).ok()
    } else {
        None
    };
    let mut roadmaps = place.as_ref().map(Roadmaps::new);

    for (mid, deps) in deps_map {
        let ptr = format!("{rel_label}#/milestones/{mid}/dependsOn");
        for dep in deps {
            let Some((target_repo, target_mid)) = dep.split_once(':') else {
                if !seen_ids.contains(dep) {
                    violations.push(schema_violation(
                        "ROADMAP_UNKNOWN_DEPENDENCY",
                        ptr.clone(),
                        format!("milestone `{mid}` depends on unknown milestone `{dep}`"),
                    ));
                }
                continue;
            };
            let Some(place_ref) = place.as_ref() else {
                not_checked.push(RoadmapUnchecked {
                    path: ptr.clone(),
                    message: format!(
                        "cross-repository dependency `{dep}`: not checked, repository index unavailable"
                    ),
                });
                continue;
            };
            if target_repo == place_ref.here {
                if !seen_ids.contains(target_mid) {
                    violations.push(schema_violation(
                        "ROADMAP_UNKNOWN_DEPENDENCY",
                        ptr.clone(),
                        format!("milestone `{mid}` depends on unknown milestone `{dep}`"),
                    ));
                }
                continue;
            }
            let covered = place_ref
                .covered
                .iter()
                .find(|entry| entry.name == target_repo);
            if !covered.is_some_and(|entry| entry.readable) {
                not_checked.push(RoadmapUnchecked {
                    path: ptr.clone(),
                    message: format!(
                        "cross-repository dependency `{dep}`: not checked, repository `{target_repo}` is not readable here"
                    ),
                });
                continue;
            }
            if let Some(rm) = roadmaps.as_mut() {
                if rm
                    .validate_direct(&place_ref.here, std::slice::from_ref(dep))
                    .is_err()
                {
                    // Distinguish unreadable remote roadmap from genuinely missing milestone.
                    let mem = rm.judge_with_direct(
                        &place_ref.here,
                        None,
                        "",
                        &[],
                        &[],
                        std::slice::from_ref(dep),
                    );
                    let unreadable = mem
                        .ok()
                        .and_then(|m| m.milestones_unknown)
                        .is_some_and(|u| !u.not_read.is_empty() || u.closed_repositories.is_some());
                    if unreadable {
                        not_checked.push(RoadmapUnchecked {
                            path: ptr.clone(),
                            message: format!(
                                "cross-repository dependency `{dep}`: not checked, roadmap of `{target_repo}` was not read"
                            ),
                        });
                    } else {
                        violations.push(schema_violation(
                            "ROADMAP_UNKNOWN_DEPENDENCY",
                            ptr.clone(),
                            format!("milestone `{mid}` depends on unknown milestone `{dep}`"),
                        ));
                    }
                }
            }
        }
    }
}

/// Unified DAG cycle detection across:
/// 1. Milestone `dependsOn` edges,
/// 2. Standing open `work.block` edges (when the works database is readable),
/// 3. Workflow step `requires` edges (when workflow definitions are configured).
pub(crate) fn detect_unified_cycles(
    repo: &Path,
    rel_label: &str,
    deps_map: &BTreeMap<String, Vec<String>>,
    known: &BTreeSet<String>,
    violations: &mut Vec<RoadmapViolation>,
) {
    // 1. Milestone dependsOn graph (preserve clean milestone id labels and pointer).
    let mut milestone_graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (mid, deps) in deps_map {
        let local: Vec<String> = deps
            .iter()
            .filter(|dep| known.contains(dep.as_str()))
            .cloned()
            .collect();
        milestone_graph.insert(mid.clone(), local);
    }
    report_cycles(&milestone_graph, violations, |node, path_str| {
        schema_violation(
            "ROADMAP_DEPENDENCY_CYCLE",
            format!("{rel_label}#/milestones/{node}/dependsOn"),
            format!("milestone dependency cycle detected: {path_str}"),
        )
    });

    // 2. Standing open work.block edges (when the works DB is readable).
    if let Ok(place) = Place::enter_without_items(repo, None) {
        if let Ok(edges) = open_block_edges(&place) {
            if !edges.is_empty() {
                let mut work_graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for ((from_repo, from_id), (to_repo, to_id)) in edges {
                    let from = if from_repo == place.here {
                        from_id
                    } else {
                        format!("{from_repo}:{from_id}")
                    };
                    let to = if to_repo == place.here {
                        to_id
                    } else {
                        format!("{to_repo}:{to_id}")
                    };
                    work_graph.entry(from).or_default().push(to);
                }
                report_cycles(&work_graph, violations, |_node, path_str| {
                    schema_violation(
                        "ROADMAP_DEPENDENCY_CYCLE",
                        format!("{rel_label}#/works"),
                        format!("work block dependency cycle detected: {path_str}"),
                    )
                });
            }
        }
    }

    // 3. Workflow step `requires` edges (when workflows are configured).
    // Read `defs.versions` directly because `defs.effective` drops workflows with invalid `requires` cycles.
    if let Ok(defs) = crate::workflow::define::Definitions::load(repo) {
        if defs.configured {
            for (wf_key, version) in &defs.versions {
                let Some(wf) = &version.def else {
                    continue;
                };
                let mut wf_graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for step in &wf.steps {
                    if let Some(reqs) = &step.requires {
                        if !reqs.is_empty() {
                            wf_graph.insert(step.id.clone(), reqs.clone());
                        }
                    }
                }
                report_cycles(&wf_graph, violations, |_node, path_str| {
                    schema_violation(
                        "ROADMAP_DEPENDENCY_CYCLE",
                        format!("{rel_label}#/workflows/{wf_key}"),
                        format!("workflow `{wf_key}` dependency cycle detected: {path_str}"),
                    )
                });
            }
        }
    }
}

fn report_cycles<F>(
    graph: &BTreeMap<String, Vec<String>>,
    violations: &mut Vec<RoadmapViolation>,
    make_violation: F,
) where
    F: Fn(&str, &str) -> RoadmapViolation,
{
    struct DfsState<'a> {
        graph: &'a BTreeMap<String, Vec<String>>,
        color: BTreeMap<&'a str, u8>,
        stack: Vec<&'a str>,
        reported: BTreeSet<String>,
    }

    fn dfs<'a, F>(
        node: &'a str,
        st: &mut DfsState<'a>,
        violations: &mut Vec<RoadmapViolation>,
        make_violation: &F,
    ) where
        F: Fn(&str, &str) -> RoadmapViolation,
    {
        st.color.insert(node, 1);
        st.stack.push(node);
        if let Some(neighbors) = st.graph.get(node) {
            for next in neighbors {
                let next_str = next.as_str();
                match st.color.get(next_str).copied().unwrap_or(0) {
                    0 => {
                        if st.graph.contains_key(next_str) {
                            dfs(next_str, st, violations, make_violation);
                        }
                    }
                    1 => {
                        if let Some(pos) = st.stack.iter().position(|&n| n == next_str) {
                            let mut cycle: Vec<&str> = st.stack[pos..].to_vec();
                            cycle.push(next_str);
                            let path_str = cycle.join(" -> ");
                            if st.reported.insert(path_str.clone()) {
                                violations.push(make_violation(node, &path_str));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let _ = st.stack.pop();
        st.color.insert(node, 2);
    }

    let mut st = DfsState {
        graph,
        color: BTreeMap::new(),
        stack: Vec::new(),
        reported: BTreeSet::new(),
    };
    for node in graph.keys() {
        if st.color.get(node.as_str()).copied().unwrap_or(0) == 0 {
            dfs(node.as_str(), &mut st, violations, &make_violation);
        }
    }
}

/// Enforce `roadmap.require_owner` and `roadmap.require_target` on non-done milestones.
///
/// Milestones that carry `doneAt` or whose computed state is [`super::count::MilestoneState::Done`] are never
/// required to supply a retroactive `owner` or `target`.
pub(crate) fn check_required_fields(
    repo: &Path,
    rel_label: &str,
    cfg: &RoadmapSection,
    raw_doc: &str,
    milestones_arr: &[Value],
    violations: &mut Vec<RoadmapViolation>,
) {
    if !cfg.require_owner && !cfg.require_target {
        return;
    }
    let done_set = parse(raw_doc).map_or_default(|parsed| milestones::done_ids(repo, &parsed));
    let ledger_targets = if cfg.require_target {
        super::events::summarize_by_milestone(repo)
    } else {
        HashMap::new()
    };

    for (idx, item) in milestones_arr.iter().enumerate() {
        let Some(m_obj) = item.as_object() else {
            continue;
        };
        let id = m_obj.get("id").and_then(Value::as_str).unwrap_or("");
        let has_done_at = m_obj
            .get("doneAt")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if has_done_at || (!id.is_empty() && done_set.contains(id)) {
            continue;
        }
        let base_ptr = format!("{rel_label}#/milestones/{idx}");
        if cfg.require_owner
            && m_obj
                .get("owner")
                .and_then(Value::as_str)
                .is_none_or(|s| s.trim().is_empty())
        {
            violations.push(schema_violation(
                "ROADMAP_OWNER_REQUIRED",
                format!("{base_ptr}/owner"),
                format!(
                    "milestone `{id}` is missing required `owner` (`roadmap.require_owner: true`)"
                ),
            ));
        }
        let has_roadmap_target = m_obj
            .get("target")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        let has_ledger_target = !id.is_empty()
            && ledger_targets
                .get(id)
                .and_then(|summary| summary.latest_target)
                .is_some();
        if cfg.require_target && !has_roadmap_target && !has_ledger_target {
            violations.push(schema_violation(
                "ROADMAP_TARGET_REQUIRED",
                format!("{base_ptr}/target"),
                format!("milestone `{id}` is missing required `target` (`roadmap.require_target: true`)"),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn milestones_reader_01_the_two_new_members_are_optional() {
        let read = parse(
            r#"{"schemaVersion": 2, "milestones": [
                {"id": "b", "title": "B", "order": 2, "links": {"items": ["design#login"], "works": ["w1"]}},
                {"id": "a", "title": "A", "order": 1, "dependsOn": ["b"], "links": {"canon": ["login"]}}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            read.iter().map(|held| held.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(read[0].links.items.is_empty() && read[0].links.works.is_empty());
        assert_eq!(read[1].links.items, ["design#login"]);
        assert_eq!(read[1].links.works, ["w1"]);
    }

    #[test]
    fn milestones_reader_02_a_document_that_does_not_read_says_why() {
        for (text, why) in [
            (r#"{"schemaVersion": 1, "milestones": []}"#, "schemaVersion"),
            (
                r#"{"schemaVersion": 2, "milestones": [{"id": "a", "title": "A", "order": 1, "links": {"items": "design#a"}}]}"#,
                "invalid type",
            ),
        ] {
            let said = parse(text).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
    }

    #[test]
    fn depends_on_ref_accepts_local_and_cross_repo() {
        assert!(is_depends_on_ref("m1-launch"));
        assert!(is_depends_on_ref("acme/api:m1-launch"));
        assert!(!is_depends_on_ref("acme:m1-launch"));
        assert!(!is_depends_on_ref("acme/api:Bad_Slug"));
        assert!(!is_depends_on_ref(""));
    }
}
