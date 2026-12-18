//! What a closed change sets aside (0.42 `change-drop`).
//!
//! A human closes a change with `canon changes defer` or `canon changes drop`
//! (a [`ChangeState`] record); a closed change reads as if it were not in the
//! change list of any subject, and the scenarios only it made are set aside.
//! Every reader that asks "what does this subject still require" goes through
//! the folds of [`GateContext`], which consult [`SetAside`], so `canon gate
//! check`, `canon status`, `canon subjects move` and the staleness, verdict and
//! divergence checks answer the same question the same way.
//!
//! # Two halves
//! - [`SetAside::closed`] comes from the `change_state` records alone
//!   ([`SetAside::from_states`], filled by [`GateContext::load`]): a change's
//!   current state is its latest record's, and it is closed when that is
//!   `deferred` or `dropped`. No git and no `.feature` file is read for it, so
//!   a change-level requirement (a chore's evidence after approval, its change
//!   review) goes away in every clone.
//! - [`SetAside::scenarios`] and [`SetAside::ignored`] need what the ledger
//!   does not hold: the flow tags (`@flow:<change>.<F-id>`) and the creation
//!   time of each scenario, both in the `.feature` files, and the time the
//!   change's brief was first committed. `canon-cli` reads those and fills the
//!   two fields (`set_aside::attach`) before any derived value is read; a
//!   context without them sets nothing aside at scenario level.
//!
//! The set is computed on every read and stored nowhere, so reopening a change
//! has nothing to delete.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::{ApprovalRelay, ChangeDecision, ChangeId, ChangeState, ProjectId, ScenarioId};
use chrono::{DateTime, Utc};

use crate::context::{GateCheck, GateContext};
use crate::failure_class::{FailureClass, Violation};
/// A change whose latest decision closes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedChange {
    pub change_id: ChangeId,
    /// `Deferred` or `Dropped`, never `Reopened`.
    pub state: ChangeDecision,
    pub reason: String,
    pub refs: Vec<String>,
    pub approver: String,
    /// When the decision was recorded: the end of the change's window.
    pub at: DateTime<Utc>,
    pub relay: Option<ApprovalRelay>,
}

/// Why a closed change's tag on a scenario did not set the scenario aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IgnoredReason {
    /// The scenario's `.feature` file carries no readable creation time.
    NoCreationTime,
    /// The creation time is outside the closed change's window.
    OutsideWindow,
    /// Git could not say when the change's brief was first committed (a shallow clone).
    HistoryUnavailable,
}

impl IgnoredReason {
    /// The spelling the reports use.
    pub const fn as_str(self) -> &'static str {
        match self {
            IgnoredReason::NoCreationTime => "no_creation_time",
            IgnoredReason::OutsideWindow => "outside_window",
            IgnoredReason::HistoryUnavailable => "history_unavailable",
        }
    }
}

/// A closed change's `@flow:` tag that left its scenario required.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct IgnoredTag {
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub change_id: ChangeId,
    pub reason: IgnoredReason,
}

/// What the closed changes take out of the requirements (module doc).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetAside {
    /// The changes whose latest decision closes them.
    pub closed: BTreeMap<ChangeId, ClosedChange>,
    /// The scenarios only a closed change made, with the closed changes that made them.
    pub scenarios: BTreeMap<(ProjectId, ScenarioId), Vec<ChangeId>>,
    /// The closed-change tags that did not set their scenario aside.
    pub ignored: Vec<IgnoredTag>,
}

impl SetAside {
    /// The closed changes of `states`: the head of each change's `supersedes` chain (or latest record for legacy chains), when it is `deferred` or `dropped`.
    pub fn from_states(states: &[ChangeState]) -> Self {
        let mut by_change: BTreeMap<ChangeId, Vec<&ChangeState>> = BTreeMap::new();
        for state in states {
            by_change
                .entry(state.change_id.clone())
                .or_default()
                .push(state);
        }
        let mut closed = BTreeMap::new();
        for (change_id, group) in by_change {
            if let Ok(Some(head)) = resolve_chain_head(&change_id, &group) {
                if head.state.is_closed() {
                    closed.insert(
                        change_id.clone(),
                        ClosedChange {
                            change_id,
                            state: head.state,
                            reason: head.reason.clone(),
                            refs: head.refs.clone(),
                            approver: head.approver.clone(),
                            at: head.envelope.at,
                            relay: head.relay.clone(),
                        },
                    );
                }
            }
        }
        Self {
            closed,
            scenarios: BTreeMap::new(),
            ignored: Vec::new(),
        }
    }
    /// Whether `change` is deferred or dropped now.
    pub fn is_closed(&self, change: &ChangeId) -> bool {
        self.closed.contains_key(change)
    }

    /// Whether scenario `(project, scenario)` is set aside.
    pub fn is_set_aside(&self, project: &ProjectId, scenario: &ScenarioId) -> bool {
        !self.scenarios.is_empty()
            && self
                .scenarios
                .contains_key(&(project.clone(), scenario.clone()))
    }

    /// Whether nothing is closed: every read is as it was before `change_state`.
    pub fn is_empty(&self) -> bool {
        self.closed.is_empty()
    }

    /// Whether any closed change's window could not be read, so scenarios were left required for want of history.
    pub fn history_unavailable(&self) -> bool {
        self.ignored
            .iter()
            .any(|tag| tag.reason == IgnoredReason::HistoryUnavailable)
    }
}

/// Resolve the unique head of one change's `change_state` chain (0.58b F4).
///
/// When any record for `change_id` is 0.58b (`schema >= 3`) or carries `supersedes`,
/// the records must form a single linear chain via `supersedes` (one unique head,
/// every `supersedes` target present, zero cycles), else returns a blocking
/// [`FailureClass::ChangeStateFork`] violation. Pure pre-0.58b legacy chains fall back
/// to `(at, schema, digest)` ordering.
pub fn resolve_chain_head<'a>(
    change_id: &ChangeId,
    group: &[&'a ChangeState],
) -> Result<Option<&'a ChangeState>, Violation> {
    if group.is_empty() {
        return Ok(None);
    }
    let uses_chain = group
        .iter()
        .any(|s| s.envelope.schema >= 3 || s.supersedes.is_some());
    if !uses_chain {
        let owned: Vec<ChangeState> = group.iter().copied().cloned().collect();
        let latest = crate::spec_coverage::latest_by_key(&owned, |s| s.change_id.clone());
        let winner = latest.first();
        return Ok(winner.and_then(|w| group.iter().copied().find(|g| *g == *w)));
    }
    let mut by_digest: BTreeMap<String, &'a ChangeState> = BTreeMap::new();
    for &state in group {
        let digest = state
            .envelope
            .digest
            .clone()
            .or_else(|| {
                serde_json::to_value(state)
                    .ok()
                    .and_then(|v| canon_model::record_jcs_digest(&v).ok())
            })
            .unwrap_or_default();
        by_digest.insert(digest, state);
    }
    let mut superseded: BTreeSet<String> = BTreeSet::new();
    for &state in group {
        if let Some(parent) = state.supersedes.as_deref() {
            if !by_digest.contains_key(parent) {
                return Err(Violation::new(
                    FailureClass::ChangeStateFork,
                    change_id.as_str(),
                    format!("change_state supersedes target `{parent}` is missing"),
                ));
            }
            if !superseded.insert(parent.to_string()) {
                return Err(Violation::new(
                    FailureClass::ChangeStateFork,
                    change_id.as_str(),
                    format!("two change_state records supersede `{parent}` (fork)"),
                ));
            }
        }
    }
    let heads: Vec<(&String, &&'a ChangeState)> = by_digest
        .iter()
        .filter(|(d, _)| !superseded.contains(d.as_str()))
        .collect();
    if heads.len() != 1 {
        return Err(Violation::new(
            FailureClass::ChangeStateFork,
            change_id.as_str(),
            format!(
                "expected exactly 1 head in change_state supersedes chain, found {}",
                heads.len()
            ),
        ));
    }
    let (head_digest, &head) = heads[0];
    // Walk from the unique head back through `supersedes` to verify zero cycles and full connectivity.
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut cursor = Some(head_digest.as_str());
    while let Some(d) = cursor {
        if !visited.insert(d) {
            return Err(Violation::new(
                FailureClass::ChangeStateFork,
                change_id.as_str(),
                format!("cycle detected in change_state supersedes chain at `{d}`"),
            ));
        }
        cursor = by_digest.get(d).and_then(|s| s.supersedes.as_deref());
    }
    if visited.len() != by_digest.len() {
        return Err(Violation::new(
            FailureClass::ChangeStateFork,
            change_id.as_str(),
            "disconnected cycle detected in change_state supersedes chain",
        ));
    }
    Ok(Some(head))
}

/// Validate every change's `change_state` `supersedes` chain (0.58b F4).
pub fn validate_change_state_chains(states: &[ChangeState]) -> Vec<Violation> {
    let mut by_change: BTreeMap<ChangeId, Vec<&ChangeState>> = BTreeMap::new();
    for state in states {
        by_change
            .entry(state.change_id.clone())
            .or_default()
            .push(state);
    }
    let mut violations = Vec::new();
    for (change_id, group) in by_change {
        if let Err(violation) = resolve_chain_head(&change_id, &group) {
            violations.push(violation);
        }
    }
    violations
}

/// Return the unique approved head of `change_id`'s `supersedes` chain (0.58b F4).
pub fn approved_head<'a>(
    states: &'a [ChangeState],
    change_id: &ChangeId,
) -> Option<&'a ChangeState> {
    let group: Vec<&ChangeState> = states
        .iter()
        .filter(|s| &s.change_id == change_id)
        .collect();
    match resolve_chain_head(change_id, &group) {
        Ok(Some(head)) if head.state == ChangeDecision::Approved => Some(head),
        _ => None,
    }
}

/// Blocking gate check enforcing linear `change_state` `supersedes` chains (0.58b F4).
#[derive(Debug)]
pub struct ChangeStateChainCheck;

impl GateCheck for ChangeStateChainCheck {
    fn name(&self) -> &'static str {
        "change-state-chain"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        validate_change_state_chains(&ctx.change_states)
    }
}

/// The latest [`ChangeState`] of each change, in change order: the unique head of each change's `supersedes` chain (falling back to latest-by-key only if forked).
pub fn latest_states(states: &[ChangeState]) -> Vec<&ChangeState> {
    let mut by_change: BTreeMap<&ChangeId, Vec<&ChangeState>> = BTreeMap::new();
    for state in states {
        by_change.entry(&state.change_id).or_default().push(state);
    }
    let mut out = Vec::with_capacity(by_change.len());
    for (change_id, group) in by_change {
        match resolve_chain_head(change_id, &group) {
            Ok(Some(head)) => out.push(head),
            Ok(None) => {}
            Err(_) => {
                let owned: Vec<ChangeState> = group.iter().copied().cloned().collect();
                if let Some(winner) =
                    crate::spec_coverage::latest_by_key(&owned, |s| s.change_id.clone()).first()
                {
                    if let Some(found) = group.iter().copied().find(|g| *g == *winner) {
                        out.push(found);
                    }
                }
            }
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use canon_model::{Actor, Envelope, RecordKind, RoleId};

    fn state(
        change: &str,
        state: ChangeDecision,
        offset: i64,
        supersedes: Option<&str>,
    ) -> ChangeState {
        let at = DateTime::UNIX_EPOCH + chrono::Duration::seconds(1_800_000_000 + offset);
        let mut envelope = Envelope::current(
            RecordKind::ChangeState,
            at,
            Actor::new("someone", RoleId::parse("planner").unwrap()),
        );
        let mut rec = ChangeState::new(
            envelope.clone(),
            ChangeId::parse(change).unwrap(),
            state,
            "why",
            vec!["ref".to_string()],
            "journey",
        );
        rec.supersedes = supersedes.map(str::to_string);
        let value = serde_json::to_value(&rec).unwrap();
        envelope.digest = Some(canon_model::record_jcs_digest(&value).unwrap());
        rec.envelope = envelope;
        rec
    }

    #[test]
    fn the_latest_record_of_a_change_decides_whether_it_is_closed() {
        let a0 = state("a", ChangeDecision::Deferred, 0, None);
        let a1 = state(
            "a",
            ChangeDecision::Reopened,
            10,
            a0.envelope.digest.as_deref(),
        );
        let b0 = state("b", ChangeDecision::Deferred, 0, None);
        let b1 = state(
            "b",
            ChangeDecision::Dropped,
            10,
            b0.envelope.digest.as_deref(),
        );
        let c0 = state("c", ChangeDecision::Reopened, 0, None);
        let states = vec![a0, a1, b0, b1, c0];
        let set = SetAside::from_states(&states);
        assert!(
            !set.is_closed(&ChangeId::parse("a").unwrap()),
            "a reopened change is open"
        );
        assert_eq!(
            set.closed
                .get(&ChangeId::parse("b").unwrap())
                .map(|c| c.state),
            Some(ChangeDecision::Dropped)
        );
        assert!(!set.is_closed(&ChangeId::parse("c").unwrap()));
        assert!(!set.is_closed(&ChangeId::parse("never-decided").unwrap()));
        assert_eq!(set.closed.len(), 1);
        assert!(validate_change_state_chains(&states).is_empty());
    }

    #[test]
    fn forked_or_missing_supersedes_chain_reports_change_state_fork() {
        let f0 = state("forked", ChangeDecision::Deferred, 0, None);
        let f1 = state("forked", ChangeDecision::Reopened, 10, None);
        let violations = validate_change_state_chains(&[f0, f1]);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].class, FailureClass::ChangeStateFork);

        let missing = state(
            "missing-parent",
            ChangeDecision::Approved,
            0,
            Some("sha256:0000000000000000000000000000000000000000000000000000000000000000"),
        );
        let violations = validate_change_state_chains(&[missing]);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].class, FailureClass::ChangeStateFork);
    }

    #[test]
    fn nothing_is_set_aside_until_a_scenario_is_listed() {
        let set = SetAside::from_states(&[state("a", ChangeDecision::Deferred, 0, None)]);
        let (project, scenario) = (
            ProjectId::parse("root").unwrap(),
            ScenarioId::parse("x.y.01").unwrap(),
        );
        assert!(!set.is_set_aside(&project, &scenario));
    }
}
