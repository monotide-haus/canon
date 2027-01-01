//! Composition: a version's effective steps, built from its `extends` chain.

use std::collections::BTreeMap;

use canon_model::files::workflow::{StepEntry, WorkflowFile};

use super::{Definitions, Effective, Origin, Problem, Step};

impl Definitions {
    // ------------------------------------------------------------------------------------------------ composition

    pub(crate) fn resolve_all(&mut self) {
        let keys: Vec<String> = self.versions.keys().cloned().collect();
        let mut memo: BTreeMap<String, Option<Effective>> = BTreeMap::new();
        for key in keys {
            let mut stack = Vec::new();
            self.resolve_key(&key, &mut memo, &mut stack);
        }
        for (key, effective) in memo {
            match effective {
                Some(effective) => {
                    self.effective.insert(key, effective);
                }
                None => {
                    self.broken.insert(key);
                }
            }
        }
    }

    fn resolve_key(
        &mut self,
        key: &str,
        memo: &mut BTreeMap<String, Option<Effective>>,
        stack: &mut Vec<String>,
    ) -> Option<Effective> {
        if let Some(done) = memo.get(key) {
            return done.clone();
        }
        let version = self.versions.get(key)?.clone();
        let def = version.def.clone()?;
        if self.broken.contains(key) {
            memo.insert(key.to_string(), None);
            return None;
        }
        let file = version.file.as_str();
        let before = self.problems.len();
        let (steps, chain, inherited) = match &def.extends {
            None => (
                self.base_steps(key, file, &def),
                vec![key.to_string()],
                None,
            ),
            Some(parent_key) => {
                if let Some(at) = stack.iter().position(|k| k == parent_key) {
                    let mut cycle: Vec<&str> = stack[at..].iter().map(String::as_str).collect();
                    cycle.push(key);
                    cycle.push(parent_key);
                    self.problems.push(Problem::new(
                        file,
                        "/extends",
                        format!("`extends` makes a cycle: {}", cycle.join(" → ")),
                    ));
                    memo.insert(key.to_string(), None);
                    return None;
                }
                if parent_key == key {
                    self.problems.push(Problem::new(
                        file,
                        "/extends",
                        "a workflow cannot extend itself",
                    ));
                    memo.insert(key.to_string(), None);
                    return None;
                }
                if !self.versions.contains_key(parent_key) {
                    let defined = self.keys().join(", ");
                    self.problems.push(Problem::new(
                        file,
                        "/extends",
                        format!("`{parent_key}` names no workflow version; defined: {defined}"),
                    ));
                    memo.insert(key.to_string(), None);
                    return None;
                }
                stack.push(key.to_string());
                let parent = self.resolve_key(parent_key, memo, stack);
                stack.pop();
                let Some(parent) = parent else {
                    if !self.problems[before..].iter().any(|p| p.file == file) {
                        self.problems.push(Problem::new(
                            file,
                            "/extends",
                            format!("extends `{parent_key}`, which does not pass check"),
                        ));
                    }
                    memo.insert(key.to_string(), None);
                    return None;
                };
                let steps = self.compose(key, file, &def, parent.steps);
                let mut chain = parent.chain;
                chain.push(key.to_string());
                (steps, chain, Some(parent.rules))
            }
        };
        let (rules, found) = super::roles::compose(key, &def, inherited, &steps);
        for (pointer, message) in found {
            self.problems.push(Problem::new(file, pointer, message));
        }
        let effective = Effective {
            workflow: key.to_string(),
            id: def.id.clone(),
            version: def.version.clone(),
            title: def.title.clone(),
            file: file.to_string(),
            extends: def.extends.clone(),
            chain,
            labels: def.labels.clone(),
            steps,
            rules,
        };
        self.check_graph(file, &effective);
        let ok = self.problems.len() == before;
        let result = ok.then_some(effective);
        memo.insert(key.to_string(), result.clone());
        result
    }

    /// The steps of a workflow without `extends`: every entry a full step, `requires` defaulting to the previous step.
    fn base_steps(&mut self, key: &str, file: &str, def: &WorkflowFile) -> Vec<Step> {
        let mut steps: Vec<Step> = Vec::new();
        for (i, entry) in def.steps.iter().enumerate() {
            let at = format!("/steps/{i}");
            for (set, field) in [
                (entry.override_.is_some(), "override"),
                (entry.remove.is_some(), "remove"),
                (entry.after.is_some(), "after"),
                (entry.before.is_some(), "before"),
            ] {
                if set {
                    self.problems.push(Problem::new(
                        file,
                        format!("{at}/{field}"),
                        format!("`{field}` is for a workflow that `extends` another"),
                    ));
                }
            }
            if steps.iter().any(|s| s.id == entry.id) {
                self.problems.push(Problem::new(
                    file,
                    format!("{at}/id"),
                    format!("duplicate step id `{}`", entry.id),
                ));
                continue;
            }
            let previous = steps.last().map_or_default(|s| vec![s.id.clone()]);
            if let Some(step) = self.full_step(key, file, &at, entry, Some(previous)) {
                steps.push(step);
            }
        }
        steps
    }

    /// A step from an entry that must be complete: `title`, `evidence` and `next` (and `requires` when there is no
    /// default) are required.
    fn full_step(
        &mut self,
        key: &str,
        file: &str,
        at: &str,
        entry: &StepEntry,
        default_requires: Option<Vec<String>>,
    ) -> Option<Step> {
        let mut missing = Vec::new();
        if entry.title.is_none() {
            missing.push("title");
        }
        if entry.evidence.is_none() {
            missing.push("evidence");
        }
        if entry.next.is_none() {
            missing.push("next");
        }
        if entry.requires.is_none() && default_requires.is_none() {
            missing.push("requires");
        }
        if !missing.is_empty() {
            self.problems.push(Problem::new(
                file,
                at,
                format!(
                    "step `{}` lacks {}",
                    entry.id,
                    missing
                        .iter()
                        .map(|f| format!("`{f}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
            return None;
        }
        Some(Step {
            id: entry.id.clone(),
            title: entry.title.clone().unwrap_or_default(),
            inputs: entry.inputs.clone().unwrap_or_default(),
            outputs: entry.outputs.clone().unwrap_or_default(),
            done_when: entry.done_when.clone().unwrap_or_default(),
            evidence: entry.evidence.clone()?,
            skippable: entry.skippable.unwrap_or(false),
            not_needed_when: entry.not_needed_when.clone(),
            requires: entry
                .requires
                .clone()
                .or(default_requires)
                .unwrap_or_default(),
            next: entry.next.clone().unwrap_or_default(),
            role: entry.role.as_ref().map_or_else(Vec::new, |r| {
                r.names().into_iter().map(str::to_string).collect()
            }),
            verify: entry.verify.clone(),
            retroactive: entry.retroactive.unwrap_or_default(),
            hands_to: entry.hands_to.clone().unwrap_or_default(),
            defined_in: key.to_string(),
            origin: Origin {
                file: file.to_string(),
                pointer: at.to_string(),
            },
        })
    }

    /// The parent's effective steps with `def`'s entries applied in order (module doc).
    fn compose(
        &mut self,
        key: &str,
        file: &str,
        def: &WorkflowFile,
        mut steps: Vec<Step>,
    ) -> Vec<Step> {
        for (i, entry) in def.steps.iter().enumerate() {
            let at = format!("/steps/{i}");
            let existing = steps.iter().position(|s| s.id == entry.id);
            if entry.remove == Some(true) {
                let Some(index) = existing else {
                    self.problems.push(Problem::new(
                        file,
                        format!("{at}/id"),
                        format!("`remove` names no step `{}` of the parent", entry.id),
                    ));
                    continue;
                };
                if !steps[index].skippable {
                    self.problems.push(Problem::new(file, format!("{at}/remove"), format!("step `{}` is required in the parent (not skippable), so it cannot be removed", entry.id)));
                    continue;
                }
                let removed = steps.remove(index).id;
                for step in &mut steps {
                    step.next.retain(|id| *id != removed);
                    step.requires.retain(|id| *id != removed);
                }
                continue;
            }
            if entry.override_ == Some(true) {
                let Some(index) = existing else {
                    self.problems.push(Problem::new(
                        file,
                        format!("{at}/id"),
                        format!("`override` names no step `{}` of the parent", entry.id),
                    ));
                    continue;
                };
                let step = &mut steps[index];
                if let Some(v) = &entry.title {
                    step.title.clone_from(v);
                }
                if let Some(v) = &entry.inputs {
                    step.inputs.clone_from(v);
                }
                if let Some(v) = &entry.outputs {
                    step.outputs.clone_from(v);
                }
                if let Some(v) = &entry.done_when {
                    step.done_when.clone_from(v);
                }
                if let Some(v) = &entry.evidence {
                    step.evidence = v.clone();
                }
                if let Some(v) = entry.skippable {
                    step.skippable = v;
                }
                if let Some(v) = &entry.not_needed_when {
                    step.not_needed_when = Some(v.clone());
                }
                if let Some(v) = &entry.requires {
                    step.requires.clone_from(v);
                }
                if let Some(v) = &entry.next {
                    step.next.clone_from(v);
                }
                if let Some(v) = &entry.role {
                    step.role = v.names().into_iter().map(str::to_string).collect();
                }
                if let Some(v) = &entry.verify {
                    step.verify = Some(v.clone());
                }
                if let Some(v) = entry.retroactive {
                    step.retroactive = v;
                }
                if let Some(v) = &entry.hands_to {
                    step.hands_to.clone_from(v);
                }
                step.defined_in = key.to_string();
                step.origin = Origin {
                    file: file.to_string(),
                    pointer: at.clone(),
                };
                continue;
            }
            if existing.is_some() {
                self.problems.push(Problem::new(file, format!("{at}/id"), format!("step `{}` is already defined by the parent: set `override: true` to replace its fields", entry.id)));
                continue;
            }
            let Some(step) = self.full_step(key, file, &at, entry, None) else {
                continue;
            };
            let anchor = match (&entry.after, &entry.before) {
                (Some(_), Some(_)) => {
                    self.problems.push(Problem::new(
                        file,
                        at.clone(),
                        "set `after` or `before`, not both",
                    ));
                    continue;
                }
                (Some(after), None) => {
                    if let Some(index) = steps.iter().position(|s| s.id == *after) {
                        index + 1
                    } else {
                        self.problems.push(Problem::new(
                            file,
                            format!("{at}/after"),
                            format!("`after` names no step `{after}`"),
                        ));
                        continue;
                    }
                }
                (None, Some(before)) => {
                    if let Some(index) = steps.iter().position(|s| s.id == *before) {
                        index
                    } else {
                        self.problems.push(Problem::new(
                            file,
                            format!("{at}/before"),
                            format!("`before` names no step `{before}`"),
                        ));
                        continue;
                    }
                }
                (None, None) => steps.len(),
            };
            steps.insert(anchor, step);
        }
        steps
    }
}
