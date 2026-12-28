//! Lookups in loaded definitions: a workflow, a step, a scale, an evidence schema and who hands off to a step.

use std::collections::BTreeSet;

use canon_model::files::workflow::{EvidenceSpec, ScaleFile};

use super::lock::Standing;
use super::{Definitions, Effective, Problem, Scale, Step, Version};
use crate::cli_error::CliError;

impl Definitions {
    /// The defined versions, as `<id>@<version>`.
    pub fn keys(&self) -> Vec<&str> {
        self.versions.keys().map(String::as_str).collect()
    }

    /// The effective definition of `workflow` (`<id>@<version>`), refused when workflows are not configured, the version
    /// is not defined (`WORKFLOW_UNKNOWN`), it or a version it extends is not locked as it stands (`WORKFLOW_UNLOCKED`,
    /// `WORKFLOW_CHANGED`), or it does not pass `canon workflows check` (`WORKFLOW_UNKNOWN`).
    pub fn resolve(&self, workflow: &str) -> Result<&Effective, CliError> {
        if !self.configured {
            return Err(super::refusal("WORKFLOW_NOT_FOUND", "WORKFLOW_UNKNOWN", format!("workflow `{workflow}` is not defined: canon.yaml names no `workflows.root`")).field("/workflow").hint(atip::Hint::text(format!("add `workflows: {{ root: <dir> }}` to {} and write the definitions there, or drop --workflow and --step", crate::served::place("canon.yaml", "canon.yaml")))));
        }
        let Some(version) = self.versions.get(workflow) else {
            return Err(self.unknown(workflow));
        };
        // The version and those it extends, itself first, read from the files: a version that no longer passes check
        // (a schema of its parent was removed) still says which file changed.
        let mut chain: Vec<&Version> = Vec::new();
        let mut next = Some(version);
        while let Some(v) = next {
            if chain.iter().any(|seen| seen.key == v.key) {
                break;
            }
            chain.push(v);
            next = v
                .def
                .as_ref()
                .and_then(|def| def.extends.as_ref())
                .and_then(|parent| self.versions.get(parent));
        }
        for v in chain {
            if let Some(refusal) = Self::lock_refusal(&v.key, self.standing(v)) {
                return Err(refusal);
            }
        }
        match self.effective.get(workflow) {
            Some(effective) if !self.broken.contains(workflow) => Ok(effective),
            _ => {
                let own: Vec<String> = self
                    .problems
                    .iter()
                    .filter(|p| p.file == version.file)
                    .take(3)
                    .map(Problem::line)
                    .collect();
                Err(super::refusal("WORKFLOW_NOT_FOUND", "WORKFLOW_UNKNOWN", format!("workflow `{workflow}` does not pass `canon workflows check`{}", if own.is_empty() { String::new() } else { format!(": {}", own.join("; ")) })).field("/workflow").hint(atip::Hint::text("run `canon workflows check`, fix the definition in a new version file, and lock it")))
            }
        }
    }

    fn unknown(&self, workflow: &str) -> CliError {
        let keys = self.keys();
        let listed = if keys.is_empty() {
            format!(
                "none is defined under `{}`",
                self.config.root.as_deref().unwrap_or_default()
            )
        } else {
            format!("defined: {}", keys.join(", "))
        };
        super::refusal(
            "WORKFLOW_NOT_FOUND",
            "WORKFLOW_UNKNOWN",
            format!("`{workflow}` names no workflow version; {listed}"),
        )
        .field("/workflow")
        .expected(keys.iter().map(|k| (*k).to_string()))
        .hint(atip::Hint::text(format!(
            "pass --workflow <id>@<version>; {listed}"
        )))
    }

    /// The step `step` of `effective`, refused with `WORKFLOW_STEP_UNKNOWN` naming the defined ids.
    pub fn step<'a>(effective: &'a Effective, step: &str) -> Result<&'a Step, CliError> {
        effective.step(step).ok_or_else(|| {
            let ids = effective.step_ids();
            super::refusal(
                "WORKFLOW_STEP_NOT_FOUND",
                "WORKFLOW_STEP_UNKNOWN",
                format!(
                    "`{}` has no step `{step}`; its steps: {}",
                    effective.workflow,
                    ids.join(", ")
                ),
            )
            .field("/step")
            .expected(ids.iter().map(|id| (*id).to_string()))
            .hint(atip::Hint::text(format!(
                "pass --step with one of: {}",
                ids.join(", ")
            )))
        })
    }

    /// The steps (`(workflow, step)`) of every effective workflow whose `handsTo` names `step` of `workflow`.
    pub fn handoff_senders(&self, workflow: &str, step: &str) -> BTreeSet<(String, String)> {
        self.effective
            .values()
            .flat_map(|e| {
                e.steps
                    .iter()
                    .filter(|s| hands_to(s, workflow, step))
                    .map(|s| (e.workflow.clone(), s.id.clone()))
            })
            .collect()
    }

    /// Whether a step of any effective workflow hands to `step` of `workflow`.
    pub fn receives_handoff(&self, workflow: &str, step: &str) -> bool {
        self.effective
            .values()
            .any(|e| e.steps.iter().any(|s| hands_to(s, workflow, step)))
    }

    /// The scale file, refused like a workflow version when it is not locked as it stands or does not pass check;
    /// `None` when the repository has none.
    pub fn resolve_scale(&self) -> Result<Option<(&Scale, &ScaleFile)>, CliError> {
        let Some(scale) = &self.scale else {
            return Ok(None);
        };
        let (Some(key), Some(def)) = (&scale.key, &scale.def) else {
            return Err(super::refusal(
                "WORKFLOW_NOT_FOUND",
                "WORKFLOW_UNKNOWN",
                format!(
                    "the scale file {} does not pass `canon workflows check`",
                    scale.file
                ),
            )
            .hint(atip::Hint::text(
                "run `canon workflows check`, fix the scale file in a new version, and lock it",
            )));
        };
        let standing = Standing {
            state: self.lock_state(key, &scale.digest),
            file: &scale.file,
            digest: &scale.digest,
            schema: false,
        };
        if let Some(refusal) = Self::lock_refusal(key, standing) {
            return Err(refusal);
        }
        if self.problems.iter().any(|p| p.file == scale.file) {
            return Err(super::refusal(
                "WORKFLOW_NOT_FOUND",
                "WORKFLOW_UNKNOWN",
                format!(
                    "the scale file {} does not pass `canon workflows check`",
                    scale.file
                ),
            )
            .hint(atip::Hint::text(
                "run `canon workflows check`, fix the scale file in a new version, and lock it",
            )));
        }
        Ok(Some((scale, def)))
    }

    /// The compiled schema `spec` names, with the path naming it; `None` when it names none. A step of an effective
    /// version always has its schema compiled.
    pub fn evidence_schema<'a>(
        &'a self,
        spec: &'a EvidenceSpec,
    ) -> Option<(&'a str, &'a jsonschema::Validator)> {
        let path = spec.schema.as_deref()?;
        let validator = self.schemas.get(path)?.compiled.as_ref().ok()?;
        Some((path, validator))
    }
}

/// Whether `sender`'s `handsTo` names `step` of `workflow`.
fn hands_to(sender: &Step, workflow: &str, step: &str) -> bool {
    sender
        .hands_to
        .iter()
        .any(|h| h.workflow == workflow && h.step == step)
}
