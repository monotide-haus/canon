//! The checks of a version's effective steps: the graph, conditions, branches, handoffs, evidence and triggers.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::files::workflow::{EvidenceSpec, BUILT_IN_EVIDENCE_KINDS};

use super::lock::LockState;
use super::{Definitions, Effective, Problem, Step};

impl Definitions {
    // ------------------------------------------------------------------------------------------------ checks

    /// The checks of one effective workflow: edges that name no step, self-loops, reachability, terminal steps,
    /// evidence kinds, `handsTo` outputs and separate required branches.
    pub(crate) fn check_graph(&mut self, file: &str, effective: &Effective) {
        if effective.steps.is_empty() {
            self.problems.push(Problem::new(
                file,
                "/steps",
                "a workflow has at least one step",
            ));
            return;
        }
        let ids: BTreeSet<&str> = effective.steps.iter().map(|s| s.id.as_str()).collect();
        let mut edges_ok = true;
        for step in &effective.steps {
            let origin = &step.origin;
            for (field, list) in [("next", &step.next), ("requires", &step.requires)] {
                for target in list {
                    if *target == step.id {
                        edges_ok = false;
                        self.problems.push(Problem::new(&origin.file, format!("{}/{field}", origin.pointer), format!("step `{}` names itself in `{field}`: a step may point back to an earlier step, never to itself", step.id)));
                    } else if !ids.contains(target.as_str()) {
                        edges_ok = false;
                        self.problems.push(Problem::new(
                            &origin.file,
                            format!("{}/{field}", origin.pointer),
                            format!("step `{}`: `{field}` names no step `{target}`", step.id),
                        ));
                    }
                }
            }
            self.check_evidence_spec(
                &origin.file,
                &format!("{}/evidence", origin.pointer),
                &step.evidence,
            );
            if let Some(verify_ev) = step.verify.as_ref().and_then(|v| v.evidence.as_ref()) {
                self.check_evidence_spec(
                    &origin.file,
                    &format!("{}/verify/evidence", origin.pointer),
                    verify_ev,
                );
            }
            for (j, hand) in step.hands_to.iter().enumerate() {
                if !step.outputs.contains(&hand.output) {
                    self.problems.push(Problem::new(
                        &origin.file,
                        format!("{}/handsTo/{j}/output", origin.pointer),
                        format!(
                            "`{}` is not one of the outputs of step `{}`",
                            hand.output, step.id
                        ),
                    ));
                }
            }
        }
        if !edges_ok {
            return;
        }
        // Check `requires` edges for multi-step cycles within the workflow.
        let mut req_edges: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
        for step in &effective.steps {
            if !step.requires.is_empty() {
                req_edges.insert(
                    (effective.workflow.clone(), step.id.clone()),
                    step.requires
                        .iter()
                        .map(|r| (effective.workflow.clone(), r.clone()))
                        .collect(),
                );
            }
        }
        if let Some(cycle) = find_cycle(&req_edges) {
            let (_, first_step) = &cycle[0];
            if let Some(origin) = effective.step(first_step).map(|s| s.origin.clone()) {
                let path: Vec<&str> = cycle.iter().map(|(_, s)| s.as_str()).collect();
                self.problems.push(Problem::new(
                    &origin.file,
                    format!("{}/requires", origin.pointer),
                    format!("`requires` makes a cycle: {}", path.join(" → ")),
                ));
            }
        }
        self.check_conditions(effective);
        self.check_skips(effective);
        let first = effective.steps[0].id.as_str();
        let mut reached = effective.reachable_from(first);
        reached.insert(first.to_string());
        let terminals: BTreeSet<&str> = effective
            .steps
            .iter()
            .filter(|s| s.next.is_empty())
            .map(|s| s.id.as_str())
            .collect();
        for step in &effective.steps {
            if !reached.contains(&step.id) {
                self.problems.push(Problem::new(
                    &step.origin.file,
                    step.origin.pointer.clone(),
                    format!(
                        "step `{}` is not reachable from the first step `{first}` along `next`",
                        step.id
                    ),
                ));
            }
            if !step.next.is_empty()
                && !effective
                    .reachable_from(&step.id)
                    .iter()
                    .any(|id| terminals.contains(id.as_str()))
            {
                self.problems.push(Problem::new(
                    &step.origin.file,
                    format!("{}/next", step.origin.pointer),
                    format!(
                        "no terminal step (one with an empty `next`) is reachable from step `{}`",
                        step.id
                    ),
                ));
            }
        }
        self.check_branches(file, effective);
    }

    /// Each `notNeededWhen`: it names another step that has none and never waits for the steps naming it; `key` and
    /// `equals` come together, and then the named step comes first and requires the key in an artifact. A condition
    /// that can leave out an independent check is warned about.
    fn check_conditions(&mut self, effective: &Effective) {
        for step in &effective.steps {
            let Some(when) = &step.not_needed_when else {
                continue;
            };
            let at = format!("{}/notNeededWhen", step.origin.pointer);
            let mut problem = |part: &str, message: String| {
                self.problems.push(Problem::new(
                    &step.origin.file,
                    format!("{at}{part}"),
                    format!("step `{}`: {message}", step.id),
                ));
            };
            if when.key.is_some() != when.equals.is_some() {
                problem("", "`key` and `equals` are given together".to_string());
            }
            let Some(named) = effective.step(&when.step).filter(|s| s.id != step.id) else {
                problem(
                    "/step",
                    format!("`notNeededWhen` names no other step `{}`", when.step),
                );
                continue;
            };
            if named.not_needed_when.is_some() {
                problem(
                    "/step",
                    format!("`{}` has a `notNeededWhen` of its own", named.id),
                );
            }
            if waits_for(effective, named).contains(step.id.as_str()) {
                problem(
                    "/step",
                    format!("`{}` waits for this step along `requires`", named.id),
                );
            }
            if let Some(key) = &when.key {
                if !waits_for(effective, step).contains(named.id.as_str()) {
                    problem(
                        "/step",
                        format!("`{}` does not come first along `requires`", named.id),
                    );
                }
                let holds = |spec: &EvidenceSpec| {
                    spec.kind == "artifact" && spec.required_keys.contains(key)
                };
                if !holds(&named.evidence)
                    && !named
                        .verify
                        .as_ref()
                        .and_then(|v| v.evidence.as_ref())
                        .is_some_and(holds)
                {
                    problem(
                        "/key",
                        format!(
                            "no artifact of `{}` has `{key}` in its `requiredKeys`",
                            named.id
                        ),
                    );
                }
            }
            if step.verify.is_some() || !step.role.is_empty() {
                self.condition_warnings.push(Problem::new(
                    &step.origin.file,
                    at,
                    format!(
                        "step `{}` has a `verify` or a `role`, and `notNeededWhen` can leave it out: what decides it (`{}`) can then remove an independent check",
                        step.id, named.id
                    ),
                ));
            }
        }
    }

    /// A step somebody else verifies that `skippable: true` lets anyone settle with any rationale (0.72): the verification
    /// is then never made. Only reported.
    fn check_skips(&mut self, effective: &Effective) {
        for step in &effective.steps {
            if !step.skippable
                || !step
                    .verify
                    .as_ref()
                    .is_some_and(|verify| verify.independent)
            {
                continue;
            }
            let found = Problem::new(
                &step.origin.file,
                step.origin.pointer.as_str(),
                format!(
                    "step `{}` has an independent `verify` and `skippable: true`: a skip with any rationale settles it and nobody verifies it; say `skippable: false`, or `notNeededWhen` with the step that replaces it",
                    step.id
                ),
            );
            // A workflow that extends this one inherits the step from the same entry.
            if !self.skip_warnings.contains(&found) {
                self.skip_warnings.push(found);
            }
        }
    }

    /// Separate branches that each hold a required step (0.61.2): canon asks for every step, so they cannot be taken as
    /// alternatives. A version locked as it stands is only warned about, so it stays in use and its fix can be locked;
    /// in any other it is a problem.
    fn check_branches(&mut self, file: &str, effective: &Effective) {
        for (split, branches) in separate_required_branches(effective) {
            let locked = effective.chain.iter().all(|key| {
                self.versions
                    .get(key)
                    .is_some_and(|version| self.standing(version).state == LockState::Locked)
            });
            let named = branches
                .iter()
                .map(|(start, required)| {
                    format!(
                        "the branch from `{start}` (required: `{}`)",
                        required.join("`, `")
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let fix = if locked {
                "the version is locked and stays in use; in a new version file, make a branch skippable, or join the branches"
            } else {
                "make a branch skippable, or join the branches"
            };
            // An inherited step's entry is in another file: the shape is this version's all the same.
            let pointer = if split.origin.file == file {
                format!("{}/next", split.origin.pointer)
            } else {
                "/steps".to_string()
            };
            let found = Problem::new(
                file,
                pointer,
                format!(
                    "step `{}` splits into separate branches that each hold a required step: {named}; canon asks for every step, so they cannot be alternatives: {fix}",
                    split.id
                ),
            );
            if locked {
                self.warnings.push(found);
            } else {
                self.problems.push(found);
            }
        }
    }

    /// The `handsTo` of every effective workflow: its target exists, and the edges make no cycle.
    pub(crate) fn check_hands_to(&mut self) {
        let mut edges: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
        let mut found: Vec<(String, Problem)> = Vec::new();
        for effective in self.effective.values() {
            for step in &effective.steps {
                for (j, hand) in step.hands_to.iter().enumerate() {
                    let pointer = format!("{}/handsTo/{j}", step.origin.pointer);
                    match self.effective.get(&hand.workflow) {
                        None => found.push((
                            effective.workflow.clone(),
                            Problem::new(
                                &step.origin.file,
                                format!("{pointer}/workflow"),
                                format!(
                                    "`{}` names no workflow version that passes check",
                                    hand.workflow
                                ),
                            ),
                        )),
                        Some(target) if target.step(&hand.step).is_none() => found.push((
                            effective.workflow.clone(),
                            Problem::new(
                                &step.origin.file,
                                format!("{pointer}/step"),
                                format!("`{}` has no step `{}`", hand.workflow, hand.step),
                            ),
                        )),
                        Some(_) => edges
                            .entry((effective.workflow.clone(), step.id.clone()))
                            .or_default()
                            .push((hand.workflow.clone(), hand.step.clone())),
                    }
                }
            }
        }
        if let Some(cycle) = find_cycle(&edges) {
            let (workflow, step) = &cycle[0];
            if let Some(origin) = self
                .effective
                .get(workflow)
                .and_then(|e| e.step(step))
                .map(|s| s.origin.clone())
            {
                let path: Vec<String> = cycle.iter().map(|(w, s)| format!("{w}:{s}")).collect();
                for (w, _) in &cycle {
                    self.broken.insert(w.clone());
                }
                found.push((
                    workflow.clone(),
                    Problem::new(
                        &origin.file,
                        format!("{}/handsTo", origin.pointer),
                        format!("`handsTo` makes a cycle: {}", path.join(" → ")),
                    ),
                ));
            }
        }
        for (workflow, problem) in found {
            self.broken.insert(workflow);
            self.problems.push(problem);
        }
    }

    /// Validate one `EvidenceSpec` (on a step or on `step.verify.evidence`).
    fn check_evidence_spec(&mut self, file: &str, pointer: &str, spec: &EvidenceSpec) {
        let kind = spec.kind.as_str();
        if !BUILT_IN_EVIDENCE_KINDS.contains(&kind) && !self.config.patterns.contains_key(kind) {
            self.problems.push(Problem::new(
                file,
                format!("{pointer}/kind"),
                format!("evidence kind `{kind}` has no pattern: declare `workflows.patterns.{kind}` in {}, or use path, command, review, record or artifact", crate::served::place("canon.yaml", "canon.yaml")),
            ));
        }
        if !spec.required_keys.is_empty() && kind != "artifact" {
            self.problems.push(Problem::new(
                file,
                format!("{pointer}/requiredKeys"),
                format!("`requiredKeys` is only allowed when `kind` is `artifact` (got `{kind}`)"),
            ));
        }
        for (idx, key) in spec.required_keys.iter().enumerate() {
            if key.trim().is_empty() {
                self.problems.push(Problem::new(
                    file,
                    format!("{pointer}/requiredKeys/{idx}"),
                    "`requiredKeys` entries must not be empty",
                ));
            }
        }
        if let Some(path) = &spec.schema {
            let pointer = format!("{pointer}/schema");
            if kind != "artifact" {
                self.problems.push(Problem::new(
                    file,
                    pointer,
                    format!("`schema` is only allowed when `kind` is `artifact` (got `{kind}`)"),
                ));
            } else if let Some(why) = self
                .schemas
                .get(path)
                .and_then(|read| read.compiled.as_ref().err())
                .cloned()
            {
                self.problems.push(Problem::new(file, pointer, why));
            }
        }
    }

    /// Check that every `workflows.triggers[].require_workflows` entry resolves to a valid workflow version.
    pub(crate) fn check_triggers(&mut self) {
        let triggers = self.config.triggers.clone();
        for (i, trigger) in triggers.iter().enumerate() {
            for (j, wf_ref) in trigger.require_workflows.iter().enumerate() {
                let pointer = format!("/workflows/triggers/{i}/require_workflows/{j}");
                if !self.versions.contains_key(&wf_ref.0) {
                    self.problems.push(Problem::new(
                        "canon.yaml",
                        pointer,
                        format!(
                            "trigger `{}` names workflow `{}` which is not defined under `{}`",
                            trigger.id,
                            wf_ref.0,
                            self.config.root.as_deref().unwrap_or_default()
                        ),
                    ));
                } else if self.broken.contains(&wf_ref.0) {
                    self.problems.push(Problem::new(
                        "canon.yaml",
                        pointer,
                        format!(
                            "trigger `{}` names workflow `{}` which does not pass `canon workflows check`",
                            trigger.id, wf_ref.0
                        ),
                    ));
                }
            }
        }
    }

    /// Check that every `workflows.min_versions` entry resolves to a valid workflow version and does not
    /// deadlock against any `workflows.triggers[].require_workflows` or `scale.yaml` `always:` entry naming
    /// an older version not covered by the floor's `extends` chain.
    pub(crate) fn check_min_versions(&mut self) {
        let min_versions = self.config.min_versions.clone();
        let triggers = self.config.triggers.clone();
        let scale_levels: Vec<(String, Vec<String>)> = self
            .scale
            .as_ref()
            .and_then(|s| s.def.as_ref())
            .map(|scale| {
                scale
                    .levels
                    .iter()
                    .map(|l| (l.id.clone(), l.always.iter().map(|w| w.0.clone()).collect()))
                    .collect()
            })
            .unwrap_or_default();
        for (id, ver) in &min_versions {
            let wf = format!("{id}@{ver}");
            let pointer = format!("/workflows/min_versions/{}", super::escape(id));
            if !self.versions.contains_key(&wf) {
                self.problems.push(Problem::new(
                    "canon.yaml",
                    pointer,
                    format!(
                        "`workflows.min_versions.{id}` names workflow `{wf}` which is not defined under `{}`",
                        self.config.root.as_deref().unwrap_or_default()
                    ),
                ));
                continue;
            }
            if self.broken.contains(&wf) {
                self.problems.push(Problem::new(
                    "canon.yaml",
                    pointer,
                    format!(
                        "`workflows.min_versions.{id}` names workflow `{wf}` which does not pass `canon workflows check`"
                    ),
                ));
                continue;
            }
            let covers = |older: &str| {
                self.effective
                    .get(&wf)
                    .is_some_and(|eff| eff.chain.iter().any(|ancestor| ancestor == older))
            };
            for trigger in &triggers {
                for req in &trigger.require_workflows {
                    if super::super::progress::is_newer(&req.0, &wf) && !covers(&req.0) {
                        self.problems.push(Problem::new(
                            "canon.yaml",
                            pointer.clone(),
                            format!(
                                "`workflows.min_versions.{id}` sets floor `{wf}`, which does not extend `{}` required by trigger `{}`",
                                req.0, trigger.id
                            ),
                        ));
                    }
                }
            }
            for (level_id, always) in &scale_levels {
                for req in always {
                    if super::super::progress::is_newer(req, &wf) && !covers(req) {
                        self.problems.push(Problem::new(
                            "canon.yaml",
                            pointer.clone(),
                            format!(
                                "`workflows.min_versions.{id}` sets floor `{wf}`, which does not extend `{req}` required by scale level `{level_id}`"
                            ),
                        ));
                    }
                }
            }
        }
    }
}

/// A branch of a splitting step: the `next` that starts it, and its required steps in canonical order.
type Branch<'a> = (&'a str, Vec<&'a str>);

/// The splitting steps of `effective` (two or more `next`) with their separate branches that each hold a required step.
///
/// A branch holds every step reached from one `next` without passing the splitting step or an earlier step, one every
/// path from the first step to the splitting step passes. Only a branch that holds a terminal step is judged: one that
/// cannot end is a loop. Two branches are separate when they share no step. Every `next` names a step of `effective`.
fn separate_required_branches(effective: &Effective) -> Vec<(&Step, Vec<Branch<'_>>)> {
    let Some(first) = effective.steps.first() else {
        return Vec::new();
    };
    let splits: Vec<&Step> = effective
        .steps
        .iter()
        .filter(|step| step.next.len() > 1)
        .collect();
    if splits.is_empty() {
        return Vec::new();
    }
    let steps: BTreeMap<&str, &Step> = effective
        .steps
        .iter()
        .map(|step| (step.id.as_str(), step))
        .collect();
    let mut found = Vec::new();
    for split in splits {
        let mut wall: BTreeSet<&str> = steps
            .keys()
            .copied()
            .filter(|&id| {
                id != split.id
                    && !walk(&steps, &first.id, &BTreeSet::from([id])).contains(split.id.as_str())
            })
            .collect();
        wall.insert(&split.id);
        let judged: Vec<(&str, BTreeSet<&str>, Vec<&str>)> = split
            .next
            .iter()
            .map(|start| (start.as_str(), walk(&steps, start, &wall)))
            .filter(|(_, held)| held.iter().any(|id| steps[id].next.is_empty()))
            .map(|(start, held)| {
                let required = effective
                    .steps
                    .iter()
                    .filter(|step| {
                        !step.skippable
                            && step.not_needed_when.is_none()
                            && held.contains(step.id.as_str())
                    })
                    .map(|step| step.id.as_str())
                    .collect();
                (start, held, required)
            })
            .collect();
        let at_fault: Vec<Branch<'_>> = judged
            .iter()
            .filter(|(_, held, required)| {
                !required.is_empty()
                    && judged
                        .iter()
                        .any(|(_, other, others)| !others.is_empty() && held.is_disjoint(other))
            })
            .map(|(start, _, required)| (*start, required.clone()))
            .collect();
        if !at_fault.is_empty() {
            found.push((split, at_fault));
        }
    }
    found
}

/// The steps `from` waits for along `requires`, directly or through others.
fn waits_for<'a>(effective: &'a Effective, from: &'a Step) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut todo: Vec<&str> = from.requires.iter().map(String::as_str).collect();
    while let Some(id) = todo.pop() {
        if seen.insert(id) {
            if let Some(step) = effective.step(id) {
                todo.extend(step.requires.iter().map(String::as_str));
            }
        }
    }
    seen
}

/// The steps reached from `start` (itself included) along `next` without entering a step of `wall`.
fn walk<'a>(
    steps: &BTreeMap<&'a str, &'a Step>,
    start: &'a str,
    wall: &BTreeSet<&str>,
) -> BTreeSet<&'a str> {
    let mut reached = BTreeSet::new();
    let mut todo = vec![start];
    while let Some(id) = todo.pop() {
        if !wall.contains(id) && reached.insert(id) {
            todo.extend(steps[id].next.iter().map(String::as_str));
        }
    }
    reached
}

/// One cycle of `edges`, as its nodes in order, when there is one.
fn find_cycle(
    edges: &BTreeMap<(String, String), Vec<(String, String)>>,
) -> Option<Vec<(String, String)>> {
    fn visit(
        node: &(String, String),
        edges: &BTreeMap<(String, String), Vec<(String, String)>>,
        done: &mut BTreeSet<(String, String)>,
        path: &mut Vec<(String, String)>,
    ) -> Option<Vec<(String, String)>> {
        if let Some(at) = path.iter().position(|n| n == node) {
            return Some(path[at..].to_vec());
        }
        if done.contains(node) {
            return None;
        }
        path.push(node.clone());
        for next in edges.get(node).into_iter().flatten() {
            if let Some(cycle) = visit(next, edges, done, path) {
                return Some(cycle);
            }
        }
        path.pop();
        done.insert(node.clone());
        None
    }
    let mut done = BTreeSet::new();
    for node in edges.keys() {
        let mut path = Vec::new();
        if let Some(cycle) = visit(node, edges, &mut done, &mut path) {
            return Some(cycle);
        }
    }
    None
}
