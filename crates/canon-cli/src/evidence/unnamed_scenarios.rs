//! The indexed scenarios `add-all` found no case for, and how far behind their evidence is.

use super::report::UnnamedScenario;
use canon_gate::GateContext;
use canon_model::{ProjectId, ScenarioId, Sha};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

/// The scenarios of `project` that have declared evidence and that no case of this run's reports named (`named` holds those a case
/// did), retired and superseded ones left out, each with how far HEAD is past its latest evidence: furthest first, those git
/// cannot place last (#222).
pub(crate) fn unnamed_scenarios(
    ctx: &GateContext,
    repo: &Path,
    project: &ProjectId,
    named: &[ScenarioId],
) -> Vec<UnnamedScenario> {
    let named: HashSet<&ScenarioId> = named.iter().collect();
    let latest = canon_gate::spec_coverage::latest_by_scenario(&ctx.evidence);
    let left: Vec<(&ScenarioId, Option<&str>)> = canon_gate::spec_coverage::latest_scenarios(ctx)
        .into_iter()
        .filter(|scenario| {
            &scenario.project_id == project
                && !named.contains(&scenario.scenario_id)
                && crate::scenario_state::closed_scenario_for(
                    &ctx.scenario_states,
                    project,
                    &scenario.scenario_id,
                )
                .is_none()
        })
        .filter_map(|scenario| {
            let record = latest.get(&(project.clone(), scenario.scenario_id.clone()))?;
            Some((
                &scenario.scenario_id,
                record.evidence_sha.as_ref().map(Sha::as_str),
            ))
        })
        .collect();
    let behind = commits_behind(repo, &left.iter().filter_map(|(_, sha)| *sha).collect());
    let mut unnamed: Vec<UnnamedScenario> = left
        .into_iter()
        .map(|(id, sha)| UnnamedScenario {
            scenario_id: id.as_str().to_string(),
            commits_behind: sha.and_then(|sha| behind.get(sha).copied()),
        })
        .collect();
    unnamed.sort_by(|a, b| {
        b.commits_behind
            .cmp(&a.commits_behind)
            .then_with(|| a.scenario_id.cmp(&b.scenario_id))
    });
    unnamed
}

/// How many commits HEAD has that each of `shas` does not (`git rev-list --count <sha>..HEAD`), all from one walk of the history.
/// A commit git does not hold is left out, and every one when git gives no answer.
pub(crate) fn commits_behind<'s>(repo: &Path, shas: &BTreeSet<&'s str>) -> HashMap<&'s str, u32> {
    if shas.is_empty() {
        return HashMap::new();
    }
    let mut asked = String::from("HEAD\n");
    for sha in shas {
        asked.push_str(sha);
        asked.push('\n');
    }
    let walk = canon_store::git::GitCall::new(repo)
        .args([
            "rev-list",
            "--ignore-missing",
            "--format=%P%x09%D",
            "--stdin",
        ])
        .stdin(asked.as_bytes())
        .run();
    match walk {
        Ok(walk) => distances(&String::from_utf8_lossy(&walk.stdout), shas),
        Err(_) => HashMap::new(),
    }
}

/// [`commits_behind`] of the walk `rev-list` printed: for each commit a `commit <id>` line, then its parents and the names on it.
fn distances<'s>(walk: &str, shas: &BTreeSet<&'s str>) -> HashMap<&'s str, u32> {
    let mut at: HashMap<&str, usize> = HashMap::new();
    let mut listed: Vec<&str> = Vec::new();
    let mut head = None;
    let mut lines = walk.lines();
    while let (Some(commit), Some(line)) = (lines.next(), lines.next()) {
        let Some(commit) = commit.strip_prefix("commit ") else {
            break;
        };
        let (parents, names) = line.split_once('\t').unwrap_or((line, ""));
        if names
            .split(", ")
            .any(|name| name == "HEAD" || name.starts_with("HEAD -> "))
        {
            head = Some(listed.len());
        }
        at.insert(commit, listed.len());
        listed.push(parents);
    }
    let Some(head) = head else {
        return HashMap::new();
    };
    let parents: Vec<Vec<usize>> = listed
        .iter()
        .map(|line| {
            line.split_whitespace()
                .filter_map(|parent| at.get(parent).copied())
                .collect()
        })
        .collect();
    let mut seen = vec![0; parents.len()];
    let mut of_head = vec![false; parents.len()];
    let mut total = 0_usize;
    visit_ancestors(&parents, head, &mut seen, 1, |commit| {
        of_head[commit] = true;
        total += 1;
    });
    shas.iter()
        .zip(2..)
        .filter_map(|(sha, stamp)| {
            let from = *at.get(sha)?;
            let mut shared = 0;
            visit_ancestors(&parents, from, &mut seen, stamp, |commit| {
                shared += usize::from(of_head[commit]);
            });
            Some((*sha, u32::try_from(total - shared).ok()?))
        })
        .collect()
}

/// Calls `visit` once for `from` and for each of its ancestors; `seen` marks those of the walk `stamp`.
fn visit_ancestors(
    parents: &[Vec<usize>],
    from: usize,
    seen: &mut [usize],
    stamp: usize,
    mut visit: impl FnMut(usize),
) {
    let mut open = vec![from];
    while let Some(commit) = open.pop() {
        if seen[commit] != stamp {
            seen[commit] = stamp;
            visit(commit);
            open.extend_from_slice(&parents[commit]);
        }
    }
}

/// How many of the scenarios `evidence add-all` did not reach the text answer names.
const UNNAMED_SHOWN: usize = 10;

/// The text answer's lines for `unnamed`: how many, and the furthest behind.
pub(crate) fn say_unnamed(json: bool, project: &ProjectId, unnamed: &[UnnamedScenario]) {
    if unnamed.is_empty() {
        return;
    }
    crate::say!(
        json,
        "canon evidence add: {} scenario(s) of `{}` have evidence and no case of this run names them; furthest behind HEAD:",
        unnamed.len(),
        project.as_str()
    );
    for one in unnamed.iter().take(UNNAMED_SHOWN) {
        let behind = one.commits_behind.map_or_else(
            || "an unknown number of commits".to_string(),
            |count| format!("{count} commit(s)"),
        );
        crate::say!(json, "canon evidence add:   {} — {behind}", one.scenario_id);
    }
}
