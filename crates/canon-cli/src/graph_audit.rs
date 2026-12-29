//! `canon graph audit`: end-to-end lineage verification across directives, design items, subjects,
//! changes, milestones, workflows, works, and release tags.
//!
//! Reports forward gaps (open directives without linked items/works, empty milestones, subjects
//! without changes/scenarios), backward orphans (open works with no milestone binding and no
//! `--off-roadmap` reason, unadopted changes), unified dependency cycles across milestones, work
//! blocks, and workflow prerequisites/inheritance, and unreadable sources without leaking private
//! work details or failing unrelated reads.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use canon_gate::spec_coverage::{change_subjects, latest_subjects, subject_change_ids};
use canon_gate::{GateContext, GateCtx};
use canon_model::work_event::WorkState;
use canon_model::{paths, ChangeId, DirectiveEvent, RecordKind, SubjectStatus};
use canon_policy::SchemaRegistry;
use canon_store::git_tier::GitTier;
use canon_store::tier::TierQuery;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Deserialize as _;
use serde::Serialize;

use crate::cli::graph::GraphAuditArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::directives::DirectiveState;
use crate::reports::Report;
use crate::roadmap::count::Unread;
use crate::roadmap::{
    contained_text, load_roadmap_section, milestones, DEFAULT_CANON_ROADMAP_PATH,
};
use crate::workflow::define::Definitions;
use crate::works::items::Items;
use crate::works::list::all_for_board;
use crate::works::place::Place;
use crate::works::view;

/// One forward gap or backward orphan detected during lineage audit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphGap {
    pub kind: String,
    pub id: String,
    pub message: String,
}

/// One dependency cycle detected across milestones, work blocks, or workflows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphCycle {
    pub domain: String,
    pub nodes: Vec<String>,
    pub message: String,
}

/// High-level counts across all 8 plan-graph layers and audit findings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphAuditSummary {
    pub directives: usize,
    pub items: usize,
    pub subjects: usize,
    pub changes: usize,
    pub milestones: usize,
    pub workflows: usize,
    pub works: usize,
    pub forward_gaps: usize,
    pub backward_orphans: usize,
    pub cycles: usize,
    pub unknown_sources: usize,
    pub uncounted_private: usize,
}

/// Output payload for `canon graph audit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphAuditReport {
    pub repository: String,
    pub clean: bool,
    pub summary: GraphAuditSummary,
    pub forward_gaps: Vec<GraphGap>,
    pub backward_orphans: Vec<GraphGap>,
    pub cycles: Vec<GraphCycle>,
    pub unknown_sources: Vec<Unread>,
}

impl Report for GraphAuditReport {}

fn push_unread(dest: &mut Vec<Unread>, seen: &mut HashSet<(String, String)>, unread: Unread) {
    if seen.insert((unread.name.clone(), unread.reason.clone())) {
        dest.push(unread);
    }
}

/// Canonicalize a cycle by rotating it so the lexicographically smallest node comes first.
fn canonical_cycle(cycle: &[String]) -> Vec<String> {
    if cycle.is_empty() {
        return Vec::new();
    }
    let mut best = 0;
    for (idx, node) in cycle.iter().enumerate().skip(1) {
        if node < &cycle[best] {
            best = idx;
        }
    }
    let mut out = Vec::with_capacity(cycle.len());
    out.extend_from_slice(&cycle[best..]);
    out.extend_from_slice(&cycle[..best]);
    out
}

/// Deterministically detect directed cycles in `edges` using three-color DFS, returning canonical
/// node sequences deduplicated and sorted.
pub(crate) fn find_cycles(edges: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut state: BTreeMap<String, u8> = BTreeMap::new(); // 0 = unvisited, 1 = on stack, 2 = done
    let mut stack: Vec<String> = Vec::new();
    let mut found: BTreeSet<Vec<String>> = BTreeSet::new();

    let mut nodes: BTreeSet<String> = BTreeSet::new();
    for (u, targets) in edges {
        nodes.insert(u.clone());
        for v in targets {
            nodes.insert(v.clone());
        }
    }

    fn dfs(
        u: &str,
        edges: &BTreeMap<String, BTreeSet<String>>,
        state: &mut BTreeMap<String, u8>,
        stack: &mut Vec<String>,
        found: &mut BTreeSet<Vec<String>>,
    ) {
        state.insert(u.to_string(), 1);
        stack.push(u.to_string());
        if let Some(targets) = edges.get(u) {
            for v in targets {
                match state.get(v).copied().unwrap_or(0) {
                    0 => dfs(v, edges, state, stack, found),
                    1 => {
                        if let Some(pos) = stack.iter().position(|n| n == v) {
                            let cycle = canonical_cycle(&stack[pos..]);
                            if !cycle.is_empty() {
                                found.insert(cycle);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let _ = stack.pop();
        state.insert(u.to_string(), 2);
    }

    for node in nodes {
        if state.get(&node).copied().unwrap_or(0) == 0 {
            dfs(&node, edges, &mut state, &mut stack, &mut found);
        }
    }

    found.into_iter().collect()
}

/// Extract milestone directives listed directly in raw roadmap JSON.
fn read_roadmap_directives(repo: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let path = if let Ok(Some(sec)) = load_roadmap_section(repo) {
        sec.path
    } else {
        let default_canon = std::path::PathBuf::from(DEFAULT_CANON_ROADMAP_PATH);
        if matches!(contained_text(repo, &default_canon), Ok(Some(_))) {
            default_canon
        } else {
            std::path::PathBuf::from("spec/roadmap.json")
        }
    };
    let Ok(Some(Ok(raw))) = contained_text(repo, &path) else {
        return out;
    };
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return out;
    };
    let Some(milestones) = doc.get("milestones").and_then(serde_json::Value::as_array) else {
        return out;
    };
    let mut add = |val: Option<&serde_json::Value>| {
        if let Some(arr) = val.and_then(serde_json::Value::as_array) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    let bare = crate::directives::bare(s);
                    if !bare.is_empty() {
                        out.insert(bare.to_string());
                    }
                }
            }
        }
    };
    for entry in milestones {
        if let Some(obj) = entry.as_object() {
            add(obj.get("directives"));
            if let Some(links) = obj.get("links").and_then(serde_json::Value::as_object) {
                add(links.get("directives"));
            }
        }
    }
    out
}

/// Collect directive numbers recorded in `.canon/ledger/kind=directive_event/`.
fn read_ledger_directives(
    repo: &Path,
    unread: &mut Vec<Unread>,
    seen: &mut HashSet<(String, String)>,
) -> BTreeSet<String> {
    let mut numbers = BTreeSet::new();
    match GitTier::new(repo.join(paths::LEDGER_DIR))
        .read_shared(&TierQuery::kind(RecordKind::DirectiveEvent))
    {
        Ok(read) => {
            for v in read.violations {
                push_unread(
                    unread,
                    seen,
                    Unread {
                        name: v.subject,
                        reason: v.detail,
                    },
                );
            }
            for rec in &read.records {
                if let Ok(ev) = DirectiveEvent::deserialize(&rec.0) {
                    let bare = crate::directives::bare(&ev.directive);
                    if !bare.is_empty() {
                        numbers.insert(bare.to_string());
                    }
                }
            }
        }
        Err(err) => {
            push_unread(
                unread,
                seen,
                Unread {
                    name: paths::LEDGER_DIR.to_string(),
                    reason: err.to_string(),
                },
            );
        }
    }
    numbers
}

/// Collect workflow dependency edges (`extends` and step `requires` / self-loop `next`) for cycle detection.
fn collect_workflow_cycles(defs: &Definitions, cycles: &mut Vec<GraphCycle>) {
    let mut extends_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (key, version) in &defs.versions {
        if let Some(wf) = &version.def {
            if let Some(parent) = &wf.extends {
                extends_edges
                    .entry(key.clone())
                    .or_default()
                    .insert(parent.clone());
            }
            let mut step_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for step in &wf.steps {
                if let Some(reqs) = &step.requires {
                    for req in reqs {
                        step_edges
                            .entry(step.id.clone())
                            .or_default()
                            .insert(req.clone());
                    }
                }
                if let Some(nexts) = &step.next {
                    for next in nexts {
                        if next == &step.id {
                            step_edges
                                .entry(step.id.clone())
                                .or_default()
                                .insert(next.clone());
                        }
                    }
                }
            }
            for cyc in find_cycles(&step_edges) {
                let nodes: Vec<String> = cyc.into_iter().map(|s| format!("{key}:{s}")).collect();
                let message = format!(
                    "workflow `{key}` has a step dependency cycle: {}",
                    nodes.join(" -> ")
                );
                cycles.push(GraphCycle {
                    domain: "workflow".to_string(),
                    nodes,
                    message,
                });
            }
        }
    }

    for cyc in find_cycles(&extends_edges) {
        let message = format!("workflow inheritance cycle: {}", cyc.join(" -> "));
        cycles.push(GraphCycle {
            domain: "workflow".to_string(),
            nodes: cyc,
            message,
        });
    }
}

fn build(args: &GraphAuditArgs) -> Result<GraphAuditReport, CliError> {
    let repo = resolve_repo_root(&args.repo);
    let now = Utc::now();

    let mut unknown_sources = Vec::new();
    let mut unread_seen = HashSet::new();

    let (items, left_out) = Items::read_apart(&repo)?;
    for out in &left_out {
        push_unread(
            &mut unknown_sources,
            &mut unread_seen,
            Unread {
                name: out.source.clone(),
                reason: out.error.to_string(),
            },
        );
    }

    let mut place = Place::with_items(&repo, &items, &left_out)?;
    place.items = items;

    for covered in &place.covered {
        if !covered.readable {
            push_unread(
                &mut unknown_sources,
                &mut unread_seen,
                Unread {
                    name: covered.name.clone(),
                    reason: "repository is not readable by this caller".to_string(),
                },
            );
        } else if let Some(reason) = &covered.not_ready {
            push_unread(
                &mut unknown_sources,
                &mut unread_seen,
                Unread {
                    name: covered.name.clone(),
                    reason: reason.clone(),
                },
            );
        }
    }

    let work_rows = all_for_board(&place)?;
    let uncounted_private = work_rows.iter().filter(|row| row.found.hidden).count();
    let visible_works: Vec<_> = work_rows.iter().filter(|row| !row.found.hidden).collect();

    let milestones_doc = match milestones::roadmap(&repo) {
        Ok(Some(list)) => list,
        Ok(None) => Vec::new(),
        Err(err) => {
            push_unread(
                &mut unknown_sources,
                &mut unread_seen,
                Unread {
                    name: "roadmap".to_string(),
                    reason: err.message().to_string(),
                },
            );
            Vec::new()
        }
    };

    let gate_ctx = GateContext::load(GateCtx::from_repo(&repo), &SchemaRegistry::load(), now).ok();
    let workflow_defs = Definitions::load(&repo).ok();

    let mut forward_gaps = Vec::new();
    let mut backward_orphans = Vec::new();
    let mut cycles = Vec::new();

    // 1. Directives: gather from ledger, works, and roadmap, then audit forward linkage.
    let mut directive_numbers =
        read_ledger_directives(&repo, &mut unknown_sources, &mut unread_seen);
    directive_numbers.extend(read_roadmap_directives(&repo));
    for row in &visible_works {
        for num in row.found.work.directives() {
            if !num.is_empty() {
                directive_numbers.insert(num.to_string());
            }
        }
    }

    let directives_count = directive_numbers.len();
    if !directive_numbers.is_empty() {
        let numbers_vec: Vec<String> = directive_numbers.into_iter().collect();
        let numbers_ref: Vec<&str> = numbers_vec.iter().map(String::as_str).collect();
        match crate::directives::read::read(&repo, numbers_ref.iter().copied()) {
            Ok(read) => {
                let (lines, dir_unread) = crate::directives::list::lines(&read, &numbers_ref, true);
                for item in dir_unread {
                    push_unread(&mut unknown_sources, &mut unread_seen, item);
                }
                for line in lines {
                    match line.state {
                        DirectiveState::Open
                            if line.works.is_empty()
                                && line.beside.is_empty()
                                && line.into.is_empty() =>
                        {
                            let message = format!(
                                "open directive `{}` has no linked item or work",
                                line.directive
                            );
                            forward_gaps.push(GraphGap {
                                kind: "directive".to_string(),
                                id: line.directive,
                                message,
                            });
                        }
                        DirectiveState::Unknown => {
                            push_unread(
                                &mut unknown_sources,
                                &mut unread_seen,
                                Unread {
                                    name: format!("directive:{}", line.directive),
                                    reason: "directive state could not be determined".to_string(),
                                },
                            );
                        }
                        _ => {}
                    }
                }
            }
            Err(err) => {
                push_unread(
                    &mut unknown_sources,
                    &mut unread_seen,
                    Unread {
                        name: "directives".to_string(),
                        reason: err.message().to_string(),
                    },
                );
            }
        }
    }

    // 2. Milestones: check empty milestones, unreadable cross-repo dependencies, and local cycles.
    let mut works_bound_to_milestone: HashSet<String> = HashSet::new();
    let mut milestones_with_bound_works: HashSet<String> = HashSet::new();
    for row in &visible_works {
        if let Some(unknown) = &row.membership.milestones_unknown {
            for unread in &unknown.not_read {
                push_unread(&mut unknown_sources, &mut unread_seen, unread.clone());
            }
            if let Some(count) = unknown.closed_repositories {
                push_unread(
                    &mut unknown_sources,
                    &mut unread_seen,
                    Unread {
                        name: format!("work:{}", row.found.id),
                        reason: format!("{count} repositories you may not read"),
                    },
                );
            }
        }
        if !row.membership.milestones.is_empty() {
            works_bound_to_milestone.insert(row.found.id.clone());
            for mref in &row.membership.milestones {
                if mref.repository == place.here {
                    milestones_with_bound_works.insert(mref.id.clone());
                }
            }
        }
    }

    let local_milestone_ids: HashSet<&str> = milestones_doc.iter().map(|m| m.id.as_str()).collect();
    let mut milestone_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for m in &milestones_doc {
        let has_links = !m.links.items.is_empty()
            || !m.links.works.is_empty()
            || !m.links.chains.is_empty()
            || !m.links.canon.is_empty()
            || !m.links.changes.is_empty()
            || m.links.release.is_some()
            || milestones_with_bound_works.contains(&m.id);
        if !has_links {
            forward_gaps.push(GraphGap {
                kind: "milestone".to_string(),
                id: m.id.clone(),
                message: format!(
                    "milestone `{}` has no linked items, works, subjects, changes, or release",
                    m.id
                ),
            });
        }
        for wref in m.links.works.iter().chain(&m.links.chains) {
            works_bound_to_milestone.insert(wref.clone());
        }
        for dep in &m.depends_on {
            if let Some((other_repo, _other_id)) = dep.split_once(':') {
                if other_repo != place.here {
                    let readable = place
                        .covered
                        .iter()
                        .any(|c| c.name == other_repo && c.readable && c.not_ready.is_none());
                    if !readable {
                        push_unread(
                            &mut unknown_sources,
                            &mut unread_seen,
                            Unread {
                                name: dep.clone(),
                                reason: format!(
                                    "cross-repository roadmap `{other_repo}` is not readable"
                                ),
                            },
                        );
                    }
                    continue;
                }
            }
            if local_milestone_ids.contains(dep.as_str()) {
                milestone_edges
                    .entry(m.id.clone())
                    .or_default()
                    .insert(dep.clone());
            }
        }
    }

    for cyc in find_cycles(&milestone_edges) {
        let message = format!("milestone dependency cycle: {}", cyc.join(" -> "));
        cycles.push(GraphCycle {
            domain: "milestone".to_string(),
            nodes: cyc,
            message,
        });
    }

    // 3. Works: check backward orphans (open works outside any milestone without off_roadmap) and block cycles.
    let mut work_block_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let here_prefix = format!("{}:", place.here);
    for row in &visible_works {
        if row.found.state() != WorkState::Open {
            continue;
        }
        let has_milestone = works_bound_to_milestone.contains(&row.found.id)
            || row.membership.milestones_unknown.is_some();
        let has_off_roadmap = row
            .found
            .work
            .opening()
            .and_then(|(_, o)| o.off_roadmap.as_deref())
            .is_some_and(|r| !r.trim().is_empty());
        if !has_milestone && !has_off_roadmap {
            backward_orphans.push(GraphGap {
                kind: "work".to_string(),
                id: row.found.id.clone(),
                message: format!(
                    "open work `{}` is not linked to any milestone and has no off-roadmap reason",
                    row.found.id
                ),
            });
        }
        for wait in view::waits(&row.found) {
            if wait.kind == "block" && wait.settled.is_none() {
                let target = wait
                    .on
                    .strip_prefix(&here_prefix)
                    .unwrap_or(&wait.on)
                    .to_string();
                work_block_edges
                    .entry(row.found.id.clone())
                    .or_default()
                    .insert(target);
            }
        }
    }

    for cyc in find_cycles(&work_block_edges) {
        let message = format!("work block cycle: {}", cyc.join(" -> "));
        cycles.push(GraphCycle {
            domain: "work".to_string(),
            nodes: cyc,
            message,
        });
    }

    // 4. Subjects & changes: forward gaps on empty subjects, backward orphans on unadopted live changes.
    let mut subjects_count = 0_usize;
    let mut changes_count = 0_usize;
    if let Some(ctx) = &gate_ctx {
        let subjects = latest_subjects(ctx);
        subjects_count = subjects.len();
        for subject in &subjects {
            if matches!(
                subject.status,
                SubjectStatus::Proposed
                    | SubjectStatus::Specced
                    | SubjectStatus::Building
                    | SubjectStatus::Verifying
            ) {
                let sid = subject.subject_id.as_str();
                let has_changes = !subject_change_ids(ctx, subject).is_empty();
                let has_scenarios = ctx
                    .scenarios
                    .iter()
                    .any(|sc| sc.subject_id.as_ref().is_some_and(|s| s.as_str() == sid));
                if !has_changes && !has_scenarios {
                    forward_gaps.push(GraphGap {
                        kind: "subject".to_string(),
                        id: sid.to_string(),
                        message: format!("subject `{sid}` has no linked changes or scenarios"),
                    });
                }
            }
        }

        let mut live_changes: BTreeSet<String> = BTreeSet::new();
        let changes_dir = repo.join(paths::CHANGES_DIR);
        if let Ok(entries) = std::fs::read_dir(&changes_dir) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                    if let Some(name) = entry.file_name().to_str() {
                        if !name.is_empty() && !name.starts_with('.') {
                            live_changes.insert(name.to_string());
                        }
                    }
                }
            }
        }
        for ch in &ctx.changes {
            live_changes.insert(ch.change_id.as_str().to_string());
        }
        changes_count = live_changes.len();
        for slug in live_changes {
            if let Ok(cid) = ChangeId::parse(&slug) {
                if !ctx.set_aside.is_closed(&cid) && change_subjects(ctx, &cid).is_empty() {
                    let message = format!("change `{slug}` is not adopted by any subject");
                    backward_orphans.push(GraphGap {
                        kind: "change".to_string(),
                        id: slug,
                        message,
                    });
                }
            }
        }
    }

    // 5. Workflows: check dependency/inheritance cycles.
    let workflows_count = workflow_defs.as_ref().map_or(0, |d| d.versions.len());
    if let Some(defs) = &workflow_defs {
        collect_workflow_cycles(defs, &mut cycles);
    }

    forward_gaps.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.id.cmp(&b.id)));
    backward_orphans.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.id.cmp(&b.id)));
    cycles.sort_by(|a, b| a.domain.cmp(&b.domain).then_with(|| a.nodes.cmp(&b.nodes)));

    let clean = forward_gaps.is_empty() && backward_orphans.is_empty() && cycles.is_empty();
    let summary = GraphAuditSummary {
        directives: directives_count,
        items: place.items.items.len(),
        subjects: subjects_count,
        changes: changes_count,
        milestones: milestones_doc.len(),
        workflows: workflows_count,
        works: visible_works.len(),
        forward_gaps: forward_gaps.len(),
        backward_orphans: backward_orphans.len(),
        cycles: cycles.len(),
        unknown_sources: unknown_sources.len(),
        uncounted_private,
    };

    Ok(GraphAuditReport {
        repository: place.here,
        clean,
        summary,
        forward_gaps,
        backward_orphans,
        cycles,
        unknown_sources,
    })
}

fn print_human(report: &GraphAuditReport) {
    let status = if report.clean { "clean" } else { "issues" };
    println!("graph audit {} [{status}]", report.repository);
    let s = &report.summary;
    println!(
        "  graph: {} directives, {} items, {} subjects, {} changes, {} milestones, {} workflows, {} works",
        s.directives, s.items, s.subjects, s.changes, s.milestones, s.workflows, s.works
    );
    println!(
        "  findings: {} forward gap(s), {} backward orphan(s), {} cycle(s), {} unknown source(s)",
        s.forward_gaps, s.backward_orphans, s.cycles, s.unknown_sources
    );
    if s.uncounted_private > 0 {
        println!("  private works not counted: {}", s.uncounted_private);
    }
    for gap in &report.forward_gaps {
        println!("  [forward_gap/{}] {}: {}", gap.kind, gap.id, gap.message);
    }
    for orphan in &report.backward_orphans {
        println!(
            "  [backward_orphan/{}] {}: {}",
            orphan.kind, orphan.id, orphan.message
        );
    }
    for cyc in &report.cycles {
        println!("  [cycle/{}] {}", cyc.domain, cyc.message);
    }
    for src in &report.unknown_sources {
        println!("  [unknown] {}: {}", src.name, src.reason);
    }
}

/// CLI entrypoint for `canon graph audit`.
pub(crate) fn run(args: &GraphAuditArgs) -> u8 {
    match build(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("graph audit", &report);
                return 0;
            }
            print_human(&report);
            0
        }
        Err(e) => e.emit("canon graph audit", args.json),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_cycles_detects_simple_and_self_cycles_deterministically() {
        let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        edges.insert("m2".to_string(), ["m3".to_string()].into_iter().collect());
        edges.insert("m3".to_string(), ["m1".to_string()].into_iter().collect());
        edges.insert("m1".to_string(), ["m2".to_string()].into_iter().collect());
        edges.insert(
            "self".to_string(),
            ["self".to_string()].into_iter().collect(),
        );
        edges.insert("leaf".to_string(), BTreeSet::new());

        let found = find_cycles(&edges);
        assert_eq!(
            found,
            vec![
                vec!["m1".to_string(), "m2".to_string(), "m3".to_string()],
                vec!["self".to_string()],
            ]
        );
    }

    #[test]
    fn find_cycles_returns_empty_on_acyclic_dag() {
        let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        edges.insert(
            "m1".to_string(),
            ["m2".to_string(), "m3".to_string()].into_iter().collect(),
        );
        edges.insert("m2".to_string(), ["m4".to_string()].into_iter().collect());
        edges.insert("m3".to_string(), ["m4".to_string()].into_iter().collect());

        assert!(find_cycles(&edges).is_empty());
    }
}
