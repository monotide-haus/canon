//! Critical Path Method (CPM) scheduling, float computation, and transitive risk propagation
//! across roadmap milestones (`docs/design/020-plan-graph.md#milestone-schedule`).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use canon_model::MilestoneHealth;
use chrono::{DateTime, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::count::MilestoneState;

/// Schedule risk computed from lateness, float, blockers, declared health, and upstream dependencies.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ComputedRisk {
    #[default]
    OnTrack,
    AtRisk,
    OffTrack,
}

impl ComputedRisk {
    /// Wire string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            ComputedRisk::OnTrack => "on_track",
            ComputedRisk::AtRisk => "at_risk",
            ComputedRisk::OffTrack => "off_track",
        }
    }
}

/// Input milestone record for critical-path and risk propagation analysis.
#[derive(Debug, Clone)]
pub(crate) struct CpmMilestoneInput {
    pub(crate) id: String,
    pub(crate) state: MilestoneState,
    pub(crate) target: Option<NaiveDate>,
    pub(crate) done_at: Option<DateTime<Utc>>,
    pub(crate) depends_on: Vec<String>,
    pub(crate) blockers: Vec<String>,
    pub(crate) declared_health: Option<MilestoneHealth>,
    pub(crate) late: bool,
}

/// Per-milestone CPM schedule metrics and propagated risk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MilestoneCpm {
    pub(crate) on_critical_path: bool,
    pub(crate) total_float_days: Option<i64>,
    pub(crate) free_float_days: Option<i64>,
    pub(crate) computed_risk: ComputedRisk,
    pub(crate) root_blockers: Vec<String>,
}

/// Default calendar-day duration assigned to an unfinished milestone without target bounds so
/// topological float and critical-path depth remain well-defined.
const DEFAULT_DURATION_DAYS: i64 = 1;

/// Compute CPM forward/backward passes, total/free float, critical-path membership, computed risk,
/// and transitive root blockers for every milestone in `milestones` as of `today`.
///
/// Unknown or cross-repository dependency IDs are ignored gracefully while preserving all local
/// transitive links. If the graph contains cycles, cycle participants are skipped during
/// topological forward/backward passes without panicking and flagged conservatively as at risk.
pub(crate) fn analyze(
    milestones: &[CpmMilestoneInput],
    today: NaiveDate,
) -> HashMap<String, MilestoneCpm> {
    let n = milestones.len();
    if n == 0 {
        return HashMap::new();
    }

    let index_by_id: HashMap<&str, usize> = milestones
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id.as_str(), i))
        .collect();

    // Build local adjacency lists over unfinished milestones (done milestones contribute 0 remaining
    // work and never block downstream schedules).
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut succs: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut in_degree: Vec<usize> = vec![0; n];

    for (u, m) in milestones.iter().enumerate() {
        if m.state == MilestoneState::Done {
            continue;
        }
        let mut seen_preds = BTreeSet::new();
        for dep in &m.depends_on {
            if let Some(&p) = index_by_id.get(dep.as_str())
                && p != u
                && milestones[p].state != MilestoneState::Done
                && seen_preds.insert(p)
            {
                preds[u].push(p);
                succs[p].push(u);
                in_degree[u] += 1;
            }
        }
    }

    // Kahn's topological sort over unfinished milestones (deterministic order by index).
    let mut queue = VecDeque::new();
    for (i, m) in milestones.iter().enumerate() {
        if m.state != MilestoneState::Done && in_degree[i] == 0 {
            queue.push_back(i);
        }
    }

    let mut topo = Vec::with_capacity(n);
    while let Some(u) = queue.pop_front() {
        topo.push(u);
        for &v in &succs[u] {
            in_degree[v] = in_degree[v].saturating_sub(1);
            if in_degree[v] == 0 {
                queue.push_back(v);
            }
        }
    }

    let mut in_topo = vec![false; n];
    for &u in &topo {
        in_topo[u] = true;
    }

    // Compute calendar-day remaining duration for each acyclic unfinished milestone.
    // When a milestone declares a target date, its incremental duration is measured from the latest
    // target among its unfinished local predecessors (or `today` when none has a target), clamped
    // to at least 1 day so zero/past targets remain schedulable while preserving deadline pressure.
    let mut duration = vec![0_i64; n];
    for &u in &topo {
        let m = &milestones[u];
        duration[u] = match m.target {
            Some(target) => {
                let pred_anchor = preds[u]
                    .iter()
                    .filter(|&&p| in_topo[p])
                    .filter_map(|&p| milestones[p].target)
                    .max()
                    .unwrap_or(today);
                (target - pred_anchor).num_days().max(DEFAULT_DURATION_DAYS)
            }
            None => DEFAULT_DURATION_DAYS,
        };
    }

    // Forward pass: ES(u) = max_{p in preds(u)} EF(p), EF(u) = ES(u) + duration(u).
    let mut es = vec![0_i64; n];
    let mut ef = vec![0_i64; n];
    let mut project_finish = 0_i64;
    for &u in &topo {
        let start = preds[u]
            .iter()
            .filter(|&&p| in_topo[p])
            .map(|&p| ef[p])
            .max()
            .unwrap_or(0);
        es[u] = start;
        ef[u] = start.saturating_add(duration[u]);
        if ef[u] > project_finish {
            project_finish = ef[u];
        }
    }

    // Backward pass:
    // - Terminal unfinished nodes finish at `min(project_finish, deadline)` when a target exists
    //   and is earlier than `project_finish` (yielding negative float on infeasible/late targets)
    //   or `project_finish` when unconstrained, preserving float on shorter parallel branches.
    // - Non-terminal nodes finish at `min_{v in succs(u)} LS(v)`.
    let mut ls = vec![0_i64; n];
    let mut lf = vec![0_i64; n];
    for &u in topo.iter().rev() {
        let active_succs: Vec<usize> = succs[u].iter().copied().filter(|&v| in_topo[v]).collect();
        let finish = if active_succs.is_empty() {
            match milestones[u].target {
                Some(target) => {
                    let deadline = (target - today).num_days();
                    // If the terminal's own deadline is already earlier than its earliest finish,
                    // honour the deadline to expose negative float; otherwise align to the project
                    // horizon so shorter parallel branches retain positive slack.
                    if deadline < ef[u] {
                        deadline
                    } else {
                        project_finish
                    }
                }
                None => project_finish,
            }
        } else {
            active_succs
                .iter()
                .map(|&v| ls[v])
                .min()
                .unwrap_or(project_finish)
        };
        lf[u] = finish;
        ls[u] = finish.saturating_sub(duration[u]);
    }

    // Compute float, critical path flag, and own risk for every milestone.
    let mut total_float: Vec<Option<i64>> = vec![None; n];
    let mut free_float: Vec<Option<i64>> = vec![None; n];
    let mut on_critical = vec![false; n];
    let mut risk = vec![ComputedRisk::OnTrack; n];
    let mut root_blockers: Vec<BTreeSet<String>> = vec![BTreeSet::new(); n];

    for (u, m) in milestones.iter().enumerate() {
        if m.state == MilestoneState::Done {
            // Completed milestones have no remaining schedule risk or critical-path membership.
            let _ = m.done_at;
            continue;
        }
        let in_cycle = !in_topo[u];
        if !in_cycle {
            let tf = ls[u].saturating_sub(es[u]);
            let active_succs: Vec<usize> =
                succs[u].iter().copied().filter(|&v| in_topo[v]).collect();
            let ff = if active_succs.is_empty() {
                lf[u].saturating_sub(ef[u])
            } else {
                active_succs
                    .iter()
                    .map(|&v| es[v])
                    .min()
                    .unwrap_or(lf[u])
                    .saturating_sub(ef[u])
            };
            total_float[u] = Some(tf);
            free_float[u] = Some(ff);
            on_critical[u] = tf <= 0;
        }

        for blocker in &m.blockers {
            root_blockers[u].insert(blocker.clone());
        }

        let own_risk = if m.late
            || total_float[u].is_some_and(|tf| tf < 0)
            || m.declared_health == Some(MilestoneHealth::OffTrack)
        {
            ComputedRisk::OffTrack
        } else if !m.blockers.is_empty()
            || in_cycle
            || m.declared_health == Some(MilestoneHealth::AtRisk)
        {
            ComputedRisk::AtRisk
        } else {
            ComputedRisk::OnTrack
        };
        risk[u] = own_risk;
    }

    // Propagate upstream risk and root blockers in topological order.
    for &u in &topo {
        let mut inherited_risk = risk[u];
        let mut inherited_blockers = root_blockers[u].clone();
        for &p in &preds[u] {
            if !in_topo[p] {
                inherited_risk = inherited_risk.max(ComputedRisk::AtRisk);
                inherited_blockers.insert(milestones[p].id.clone());
                continue;
            }
            let pred_risk = risk[p];
            let propagated = match pred_risk {
                ComputedRisk::OffTrack => {
                    if total_float[u].is_none_or(|tf| tf <= 0) {
                        ComputedRisk::OffTrack
                    } else {
                        ComputedRisk::AtRisk
                    }
                }
                ComputedRisk::AtRisk => ComputedRisk::AtRisk,
                ComputedRisk::OnTrack => ComputedRisk::OnTrack,
            };
            inherited_risk = inherited_risk.max(propagated);

            if !root_blockers[p].is_empty() {
                inherited_blockers.extend(root_blockers[p].iter().cloned());
            } else if pred_risk >= ComputedRisk::OffTrack || milestones[p].late {
                inherited_blockers.insert(milestones[p].id.clone());
            }
        }
        risk[u] = inherited_risk;
        root_blockers[u] = inherited_blockers;
    }

    // For cycle participants (if any), collect direct unfinished blockers/predecessors without looping.
    for (u, m) in milestones.iter().enumerate() {
        if m.state == MilestoneState::Done || in_topo[u] {
            continue;
        }
        let mut cycle_blockers = root_blockers[u].clone();
        for &p in &preds[u] {
            if root_blockers[p].is_empty() {
                cycle_blockers.insert(milestones[p].id.clone());
            } else {
                cycle_blockers.extend(root_blockers[p].iter().cloned());
            }
        }
        root_blockers[u] = cycle_blockers;
    }

    let mut out = BTreeMap::new();
    for (u, m) in milestones.iter().enumerate() {
        out.insert(
            m.id.clone(),
            MilestoneCpm {
                on_critical_path: on_critical[u],
                total_float_days: total_float[u],
                free_float_days: free_float[u],
                computed_risk: risk[u],
                root_blockers: root_blockers[u].iter().cloned().collect(),
            },
        );
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn ms(
        id: &str,
        state: MilestoneState,
        target: Option<NaiveDate>,
        depends_on: &[&str],
        blockers: &[&str],
        late: bool,
    ) -> CpmMilestoneInput {
        CpmMilestoneInput {
            id: id.to_string(),
            state,
            target,
            done_at: None,
            depends_on: depends_on.iter().map(|s| (*s).to_string()).collect(),
            blockers: blockers.iter().map(|s| (*s).to_string()).collect(),
            declared_health: None,
            late,
        }
    }

    #[test]
    fn diamond_dag_computes_critical_path_and_float() {
        let today = date(2026, 12, 1);
        let inputs = vec![
            ms(
                "m1",
                MilestoneState::InProgress,
                Some(date(2026, 12, 6)),
                &[],
                &[],
                false,
            ),
            ms(
                "m2",
                MilestoneState::Planned,
                Some(date(2026, 12, 16)),
                &["m1"],
                &[],
                false,
            ),
            ms(
                "m3",
                MilestoneState::Planned,
                Some(date(2026, 12, 9)),
                &["m1"],
                &[],
                false,
            ),
            ms(
                "m4",
                MilestoneState::Planned,
                Some(date(2026, 12, 21)),
                &["m2", "m3"],
                &[],
                false,
            ),
        ];

        let result = analyze(&inputs, today);
        assert!(result["m1"].on_critical_path);
        assert_eq!(result["m1"].total_float_days, Some(0));
        assert_eq!(result["m1"].free_float_days, Some(0));

        assert!(result["m2"].on_critical_path);
        assert_eq!(result["m2"].total_float_days, Some(0));
        assert_eq!(result["m2"].free_float_days, Some(0));

        assert!(!result["m3"].on_critical_path);
        assert_eq!(result["m3"].total_float_days, Some(7));
        assert_eq!(result["m3"].free_float_days, Some(7));

        assert!(result["m4"].on_critical_path);
        assert_eq!(result["m4"].total_float_days, Some(0));
        assert_eq!(result["m4"].free_float_days, Some(0));
        assert_eq!(result["m4"].computed_risk, ComputedRisk::OnTrack);
    }

    #[test]
    fn transitive_risk_and_root_blockers_propagate_downstream() {
        let today = date(2026, 12, 10);
        let inputs = vec![
            ms(
                "m1",
                MilestoneState::InProgress,
                Some(date(2026, 12, 5)),
                &[],
                &["work_blocker_1"],
                true,
            ),
            ms(
                "m2",
                MilestoneState::Planned,
                Some(date(2026, 12, 15)),
                &["m1", "other/repo:external"],
                &[],
                false,
            ),
            ms(
                "m3",
                MilestoneState::Planned,
                Some(date(2026, 12, 20)),
                &["m2"],
                &[],
                false,
            ),
        ];

        let result = analyze(&inputs, today);
        assert_eq!(result["m1"].computed_risk, ComputedRisk::OffTrack);
        assert_eq!(result["m2"].computed_risk, ComputedRisk::OffTrack);
        assert_eq!(result["m3"].computed_risk, ComputedRisk::OffTrack);
        assert_eq!(result["m3"].root_blockers, vec!["work_blocker_1"]);
    }

    #[test]
    fn negative_float_occurs_when_terminal_deadline_is_infeasible() {
        let today = date(2026, 12, 1);
        let inputs = vec![
            ms(
                "m1",
                MilestoneState::InProgress,
                Some(date(2026, 12, 16)),
                &[],
                &[],
                false,
            ),
            ms(
                "m2",
                MilestoneState::Planned,
                Some(date(2026, 12, 11)),
                &["m1"],
                &[],
                false,
            ),
        ];

        let result = analyze(&inputs, today);
        assert!(result["m1"].on_critical_path);
        assert!(result["m2"].on_critical_path);
        assert!(result["m2"].total_float_days.unwrap() < 0);
        assert_eq!(result["m2"].computed_risk, ComputedRisk::OffTrack);
        assert_eq!(result["m1"].computed_risk, ComputedRisk::OffTrack);
    }

    #[test]
    fn cycle_does_not_panic_and_marks_participants_at_risk() {
        let today = date(2026, 12, 1);
        let inputs = vec![
            ms(
                "a",
                MilestoneState::Planned,
                Some(date(2026, 12, 10)),
                &["b"],
                &[],
                false,
            ),
            ms(
                "b",
                MilestoneState::Planned,
                Some(date(2026, 12, 15)),
                &["a"],
                &[],
                false,
            ),
            ms(
                "c",
                MilestoneState::Done,
                Some(date(2026, 11, 20)),
                &[],
                &[],
                false,
            ),
        ];

        let result = analyze(&inputs, today);
        assert_eq!(result["a"].total_float_days, None);
        assert_eq!(result["a"].free_float_days, None);
        assert!(!result["a"].on_critical_path);
        assert_eq!(result["a"].computed_risk, ComputedRisk::AtRisk);
        assert_eq!(result["b"].computed_risk, ComputedRisk::AtRisk);
        assert_eq!(result["c"].computed_risk, ComputedRisk::OnTrack);
    }
}
