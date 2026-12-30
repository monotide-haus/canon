//! Structural `touches` checks for delegated brief approvals (`brief.no-kind` and `brief.touches-missing`).
//!
//! When a delegation's `untouched` keeps a risk kind for a person, a brief's frontmatter must declare `touches`
//! explicitly (`brief.touches-missing`), and a `touches` list that names only paths with no risk kind (`brief.no-kind`)
//! needs a `waive` entry that an approving plan review has read.
//!
//! Prose word-list scanning was removed in 0.77.0: whether a brief involves deletion, contact, spending, or a person's
//! hands is declared structurally through `touches` and judged by the reviewer, not by scanning body words.

use std::path::Path;

use canon_ingest::brief::Brief;
use canon_model::files::brief::{Touch, Waiver};
use canon_model::files::policy_yaml::BriefsSection;
use canon_model::paths;

use crate::cli_error::CliError;

/// A `touches` that names paths and no kind.
pub const NO_KIND_RULE: &str = "brief.no-kind";
pub const TOUCHES_MISSING_RULE: &str = "brief.touches-missing";
/// The section a waiver names for a finding of the whole brief.
pub const WHOLE_BRIEF: &str = "brief";

/// Which `untouched` risk kinds any delegation entry in the policy keeps for a person.
#[derive(Debug, Clone, Default)]
pub struct Words {
    /// What the `untouched` of some `delegation:` entry holds. Nothing is asked about a brief where no entry has one.
    kept: Vec<Touch>,
}

impl Words {
    /// Reads the `delegation` `untouched` kinds from the repository at `repo`, and validates any `briefs` section if
    /// present so malformed policy YAML is still refused cleanly.
    pub fn read(repo: &Path) -> Result<Self, CliError> {
        let raw = match std::fs::read_to_string(repo.join(paths::POLICY_FILE)) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => {
                return Err(crate::cli_error::failed(
                    crate::read_cause::policy_code(&e),
                    format!("cannot read `{}`: {e}", paths::POLICY_FILE),
                )
                .hint(atip::Hint::text(crate::served::operators(
                    "make the policy file readable by this user, then run the command again",
                ))))
            }
        };
        let Ok(serde_yaml::Value::Mapping(policy)) = serde_yaml::from_str(&raw) else {
            return Ok(Self::default());
        };
        let words = Self {
            kept: crate::delegation::declared_in(&raw)
                .grants
                .into_iter()
                .filter_map(|grant| grant.scope.untouched)
                .flatten()
                .collect(),
        };
        if let Some(section) = policy.get("briefs") {
            let _: BriefsSection = serde_yaml::from_value(section.clone()).map_err(|e| {
                crate::cli_error::refused(
                    "POLICY_INVALID",
                    format!("`briefs` in {} does not read: {e}", paths::POLICY_FILE),
                )
                .hint(atip::Hint::text("fix or remove the `briefs` section in `.canon/policy.yaml`, then the owner approves the policy again (`canon policy approve`)"))
            })?;
        }
        Ok(words)
    }

    /// Whether some entry keeps anything out, so that a brief is asked what it touches.
    pub fn any_kept(&self) -> bool {
        !self.kept.is_empty()
    }
}

/// The `waive` entries of `brief` that answer a `touches` without a kind (`brief.no-kind`): the ones a review records.
pub fn answers(brief: &Brief) -> Vec<Waiver> {
    let filled = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    brief
        .frontmatter
        .iter()
        .flat_map(|front| &front.waivers)
        .filter(|entry| entry.unknown_keys.is_empty() && entry.not_text.is_empty())
        .filter_map(|entry| {
            let rule = filled(&entry.rule)?;
            if rule != NO_KIND_RULE {
                return None;
            }
            let match_text = entry.match_text.clone();
            if let Some(text) = &match_text {
                if text.trim().is_empty() {
                    return None;
                }
            }
            Some(Waiver {
                rule,
                section: filled(&entry.section)?,
                reason: filled(&entry.reason)?,
                match_text,
            })
        })
        .collect()
}

/// Whether `brief` names paths in `touches` and none of the four kinds.
pub fn names_no_kind(brief: &Brief) -> bool {
    brief.frontmatter.as_ref().is_some_and(|front| {
        front.touches.as_ref().is_some_and(Vec::is_empty) && !front.touched_paths.is_empty()
    })
}
