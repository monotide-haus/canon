//! `canon.yaml` `workflows:`: where the definitions are, and the path triggers that fire workflows.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::files::canon_yaml::{
    WorkOrderRule, WorkStageProfile, WorkflowTrigger, WorkflowsSection,
};
use canon_model::files::workflow::{ID_MAX_LENGTH, ID_PATTERN, REF_PATTERN};

use crate::cli_error::CliError;

/// `canon.yaml` `workflows:` as the commands read it.
#[derive(Debug, Clone, Default)]
pub struct Config {
    /// `workflows.root`, relative to the repository, as written.
    pub root: Option<String>,
    pub required: bool,
    pub patterns: BTreeMap<String, String>,
    /// `workflows.scale`, relative to the repository, as written.
    pub scale: Option<String>,
    /// `workflows.triggers` (0.59): path-triggered mandatory workflows.
    pub triggers: Vec<WorkflowTrigger>,
    /// `workflows.works_since` (0.77.1): RFC 3339 cutoff timestamp for `canon works close` workflow-started enforcement.
    pub works_since: Option<chrono::DateTime<chrono::Utc>>,
    /// `workflows.min_versions` (0.77.1): per-workflow minimum semver floor for newly started workflows.
    pub min_versions: BTreeMap<String, String>,
    /// `workflows.work_stages` (0.81): surface/work-kind stage, role, intake, and prior-art receipt gates.
    pub work_stages: BTreeMap<String, WorkStageProfile>,
    /// `workflows.require_surface` (0.81): require `--surface` on every `canon works open`/`describe` including `fix`.
    pub require_surface: Option<bool>,
    /// `workflows.unique_directive_work` (0.82): refuse opening a second open work targeting the same `directive:<id>`.
    pub unique_directive_work: bool,
    /// `workflows.single_assignee` (0.82): refuse assigning more than one distinct non-review performer across `--deliver` rows.
    pub single_assignee: bool,
    /// `workflows.approval_verifier` (0.85): optional external approval verifier for `workflows waive`, `gate check`, and `works hand`.
    pub approval_verifier: Option<String>,
}

fn validate_work_order_rule(base: &str, rule: &WorkOrderRule) -> Result<(), (String, String)> {
    for (j, pat) in rule.allowed_commissioners.iter().enumerate() {
        if pat.trim().is_empty() {
            return Err((
                format!("{base}/allowed_commissioners/{j}"),
                "`allowed_commissioners` pattern must not be empty".to_string(),
            ));
        }
        if let Err(err) = regex::Regex::new(&format!("^(?:{pat})$")) {
            return Err((
                format!("{base}/allowed_commissioners/{j}"),
                format!("invalid regex `{pat}` in `allowed_commissioners`: {err}"),
            ));
        }
    }
    if let Some(schema) = &rule.require_schema
        && !crate::workflow::artifact::fits_path(schema)
    {
        return Err((
            format!("{base}/require_schema"),
            format!(
                "`require_schema` path `{schema}` must be a relative path inside the repository without `..`"
            ),
        ));
    }
    Ok(())
}

/// Validate one repository-relative path glob for `workflows.triggers` or `briefs.require_refs.conditional`.
pub fn validate_glob_pattern(pattern: &str) -> Result<(), String> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err("glob pattern must not be empty".to_string());
    }
    if trimmed != pattern {
        return Err(format!(
            "glob pattern `{pattern}` has leading or trailing whitespace"
        ));
    }
    if pattern.contains(['\0', '\n', '\r']) {
        return Err(format!(
            "glob pattern `{pattern}` contains a control character"
        ));
    }
    if pattern.contains('\\') {
        return Err(format!(
            "glob pattern `{pattern}` must use `/` separators, not `\\`"
        ));
    }
    if pattern.starts_with('/') || pattern.as_bytes().get(1) == Some(&b':') {
        return Err(format!(
            "glob pattern `{pattern}` must be repository-relative, not absolute"
        ));
    }
    if pattern.split('/').any(|part| part == "..") {
        return Err(format!("glob pattern `{pattern}` must not contain `..`"));
    }
    if pattern.trim_matches('/').is_empty() {
        return Err(format!("glob pattern `{pattern}` matches nothing"));
    }
    Ok(())
}

/// Semantic validation of `workflows.min_versions`: kebab-case workflow ids and valid semver floors.
pub fn validate_min_versions(
    min_versions: &BTreeMap<String, String>,
) -> Result<(), (String, String)> {
    let id_re = regex::Regex::new(ID_PATTERN).ok();
    for (id, ver) in min_versions {
        let pointer = format!("/workflows/min_versions/{}", super::escape(id));
        if id.is_empty()
            || id.len() > ID_MAX_LENGTH
            || id_re.as_ref().is_some_and(|re| !re.is_match(id))
        {
            return Err((
                pointer,
                format!(
                    "workflow id `{id}` in `workflows.min_versions` must be kebab-case (1..={ID_MAX_LENGTH} chars)"
                ),
            ));
        }
        if semver::Version::parse(ver).is_err() {
            return Err((
                pointer,
                format!("minimum version `{ver}` for `{id}` is not a valid semver"),
            ));
        }
    }
    Ok(())
}

/// Semantic validation of `workflows.work_stages`: kebab-case profile/stage ids, unique stage ids per profile,
/// valid regex patterns in `allowed_actors` / `allowed_requesters`, and non-empty trimmed `required_fields`.
pub fn validate_work_stages(
    work_stages: &BTreeMap<String, WorkStageProfile>,
) -> Result<(), (String, String)> {
    let id_re = regex::Regex::new(ID_PATTERN).ok();
    let kebab = |name: &str| {
        !name.is_empty()
            && name.len() <= ID_MAX_LENGTH
            && id_re.as_ref().is_none_or(|re| re.is_match(name))
    };
    for (profile_name, profile) in work_stages {
        let base = format!("/workflows/work_stages/{}", super::escape(profile_name));
        if profile_name == "none" {
            return Err((
                base,
                "profile name `none` is reserved for `--surface none` (no surface)".to_string(),
            ));
        }
        if !kebab(profile_name) {
            return Err((
                base,
                format!(
                    "work_stages profile `{profile_name}` must be kebab-case (1..={ID_MAX_LENGTH} chars)"
                ),
            ));
        }
        let mut seen_stages: BTreeSet<&str> = BTreeSet::new();
        for (i, stage) in profile.stages.iter().enumerate() {
            let sbase = format!("{base}/stages/{i}");
            if !kebab(&stage.id) {
                return Err((
                    format!("{sbase}/id"),
                    format!(
                        "stage id `{}` must be kebab-case (1..={ID_MAX_LENGTH} chars)",
                        stage.id
                    ),
                ));
            }
            if !seen_stages.insert(stage.id.as_str()) {
                return Err((
                    format!("{sbase}/id"),
                    format!(
                        "duplicate stage id `{}` in profile `{profile_name}`",
                        stage.id
                    ),
                ));
            }
            if let Some(wf) = &stage.workflow
                && (wf.trim().is_empty() || wf.trim() != wf)
            {
                return Err((
                    format!("{sbase}/workflow"),
                    "stage `workflow` must be non-empty without surrounding whitespace".to_string(),
                ));
            }
            if let Some(role) = &stage.role
                && (role.trim().is_empty() || role.trim() != role)
            {
                return Err((
                    format!("{sbase}/role"),
                    "stage `role` must be non-empty without surrounding whitespace".to_string(),
                ));
            }
            for (j, pat) in stage.allowed_actors.iter().enumerate() {
                if pat.trim().is_empty() {
                    return Err((
                        format!("{sbase}/allowed_actors/{j}"),
                        "stage `allowed_actors` pattern must not be empty".to_string(),
                    ));
                }
                if let Err(err) = regex::Regex::new(&format!("^(?:{pat})$")) {
                    return Err((
                        format!("{sbase}/allowed_actors/{j}"),
                        format!("invalid regex `{pat}` in `allowed_actors`: {err}"),
                    ));
                }
            }
            if let Some(schema) = &stage.require_receipt_schema
                && !crate::workflow::artifact::fits_path(schema)
            {
                return Err((
                    format!("{sbase}/require_receipt_schema"),
                    format!(
                        "`require_receipt_schema` path `{schema}` must be a relative path inside the repository without `..`"
                    ),
                ));
            }
            for (j, entry) in stage.require_receipt_schema_by_actor.iter().enumerate() {
                if entry.actor.trim().is_empty() {
                    return Err((
                        format!("{sbase}/require_receipt_schema_by_actor/{j}/actor"),
                        "`require_receipt_schema_by_actor` actor pattern must not be empty"
                            .to_string(),
                    ));
                }
                if let Err(err) = regex::Regex::new(&format!("^(?:{})$", entry.actor)) {
                    return Err((
                        format!("{sbase}/require_receipt_schema_by_actor/{j}/actor"),
                        format!(
                            "invalid regex `{}` in `require_receipt_schema_by_actor`: {err}",
                            entry.actor
                        ),
                    ));
                }
                if !crate::workflow::artifact::fits_path(&entry.schema) {
                    return Err((
                        format!("{sbase}/require_receipt_schema_by_actor/{j}/schema"),
                        format!(
                            "`require_receipt_schema_by_actor` schema path `{}` must be a relative path inside the repository without `..`",
                            entry.schema
                        ),
                    ));
                }
                for (k, schema) in entry.hold_schemas.iter().enumerate() {
                    if !crate::workflow::artifact::fits_path(schema) {
                        return Err((
                            format!("{sbase}/require_receipt_schema_by_actor/{j}/hold_schemas/{k}"),
                            format!(
                                "`hold_schemas` schema path `{schema}` must be a relative path inside the repository without `..`"
                            ),
                        ));
                    }
                }
            }
            if let Some(max_rounds) = stage.max_rounds
                && max_rounds == 0
            {
                return Err((
                    format!("{sbase}/max_rounds"),
                    "stage `max_rounds` must be at least 1".to_string(),
                ));
            }
            if let Some(order) = &stage.require_work_order {
                validate_work_order_rule(&format!("{sbase}/require_work_order"), order)?;
            }
            if let Some(verifier) = &stage.approval_verifier
                && (verifier.trim().is_empty() || verifier.trim() != verifier)
            {
                return Err((
                    format!("{sbase}/approval_verifier"),
                    "stage `approval_verifier` must be non-empty without surrounding whitespace"
                        .to_string(),
                ));
            }
        }
        if let Some(order) = &profile.require_work_order {
            validate_work_order_rule(&format!("{base}/require_work_order"), order)?;
        }
        let is_named = |name: &String| {
            name.split_once('/').is_some_and(|(owner, name)| {
                !owner.is_empty() && !name.is_empty() && !name.contains('/')
            })
        };
        if let Some((j, name)) = profile
            .for_repositories
            .iter()
            .enumerate()
            .find(|(_, name)| !is_named(name))
        {
            return Err((
                format!("{base}/for_repositories/{j}"),
                format!("`{name}` is not a repository as `<owner>/<name>`"),
            ));
        }
        if !profile.for_repositories.is_empty() && profile.work_kinds.is_empty() {
            return Err((
                format!("{base}/for_repositories"),
                "`for_repositories` narrows what `work_kinds` activates, and this profile has no `work_kinds`"
                    .to_string(),
            ));
        }
        if let Some(schema) = &profile.require_prior_art_receipt_schema
            && !crate::workflow::artifact::fits_path(schema)
        {
            return Err((
                format!("{base}/require_prior_art_receipt_schema"),
                format!(
                    "`require_prior_art_receipt_schema` path `{schema}` must be a relative path inside the repository without `..`"
                ),
            ));
        }
        if let Some(schema) = &profile.require_close_receipt_schema
            && !crate::workflow::artifact::fits_path(schema)
        {
            return Err((
                format!("{base}/require_close_receipt_schema"),
                format!(
                    "`require_close_receipt_schema` path `{schema}` must be a relative path inside the repository without `..`"
                ),
            ));
        }
        for (j, pat) in profile.allowed_requesters.iter().enumerate() {
            if pat.trim().is_empty() {
                return Err((
                    format!("{base}/allowed_requesters/{j}"),
                    "`allowed_requesters` pattern must not be empty".to_string(),
                ));
            }
            if let Err(err) = regex::Regex::new(&format!("^(?:{pat})$")) {
                return Err((
                    format!("{base}/allowed_requesters/{j}"),
                    format!("invalid regex `{pat}` in `allowed_requesters`: {err}"),
                ));
            }
        }
        for (j, field) in profile.required_fields.iter().enumerate() {
            if field.trim().is_empty() || field.trim() != field {
                return Err((
                    format!("{base}/required_fields/{j}"),
                    "`required_fields` entry must be non-empty without surrounding whitespace"
                        .to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// Semantic validation of `workflows.triggers` beyond JSON Schema (duplicate ids, glob safety, non-empty roles).
/// Returns `(pointer, message)` for the first violation found.
pub fn validate_triggers(triggers: &[WorkflowTrigger]) -> Result<(), (String, String)> {
    let id_re = regex::Regex::new(ID_PATTERN).ok();
    let ref_re = regex::Regex::new(REF_PATTERN).ok();
    let kebab = |name: &str| {
        !name.is_empty()
            && name.len() <= ID_MAX_LENGTH
            && id_re.as_ref().is_none_or(|re| re.is_match(name))
    };
    let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
    for (i, trigger) in triggers.iter().enumerate() {
        let base = format!("/workflows/triggers/{i}");
        if !kebab(&trigger.id) {
            return Err((
                format!("{base}/id"),
                format!(
                    "trigger id `{}` must be kebab-case (1..={ID_MAX_LENGTH} chars)",
                    trigger.id
                ),
            ));
        }
        if !seen_ids.insert(trigger.id.as_str()) {
            return Err((
                format!("{base}/id"),
                format!(
                    "duplicate trigger id `{}` in `workflows.triggers`",
                    trigger.id
                ),
            ));
        }
        if trigger.paths.is_empty() {
            return Err((
                format!("{base}/paths"),
                format!(
                    "trigger `{}` must declare at least one glob in `paths`",
                    trigger.id
                ),
            ));
        }
        for (j, glob) in trigger.paths.iter().enumerate() {
            if let Err(msg) = validate_glob_pattern(glob) {
                return Err((format!("{base}/paths/{j}"), msg));
            }
        }
        for (j, glob) in trigger.exclude_paths.iter().enumerate() {
            if let Err(msg) = validate_glob_pattern(glob) {
                return Err((format!("{base}/exclude_paths/{j}"), msg));
            }
        }
        if trigger.require_workflows.is_empty() {
            return Err((
                format!("{base}/require_workflows"),
                format!(
                    "trigger `{}` must declare at least one `<id>@<version>` in `require_workflows`",
                    trigger.id
                ),
            ));
        }
        for (j, wf) in trigger.require_workflows.iter().enumerate() {
            if ref_re.as_ref().is_some_and(|re| !re.is_match(&wf.0)) {
                return Err((
                    format!("{base}/require_workflows/{j}"),
                    format!("`{}` is not `<workflow-id>@<semver>`", wf.0),
                ));
            }
        }
        for (j, role) in trigger.waive_roles.iter().enumerate() {
            if role.trim().is_empty() || role.trim() != role {
                return Err((
                    format!("{base}/waive_roles/{j}"),
                    "waive role must be a non-empty role name without leading/trailing whitespace"
                        .to_string(),
                ));
            }
        }
        for (j, reason) in trigger.waive_reasons.iter().enumerate() {
            let problem = if !kebab(reason) {
                "must be kebab-case"
            } else if trigger.waive_reasons[..j].contains(reason) {
                "is named twice"
            } else {
                continue;
            };
            return Err((
                format!("{base}/waive_reasons/{j}"),
                format!("waive reason `{reason}` {problem} (1..={ID_MAX_LENGTH} chars, each once)"),
            ));
        }
    }
    Ok(())
}

fn glob_matches(glob: &str, path: &str) -> bool {
    canon_model::path_glob::matches(glob, path)
        || (glob.contains("**/") && canon_model::path_glob::matches(&glob.replace("**/", ""), path))
}

/// Whether repository-relative `path` activates `trigger` (matches at least one `paths` glob and no `exclude_paths` glob).
pub fn trigger_matches_path(trigger: &WorkflowTrigger, path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    let normalized = normalized
        .strip_prefix("./")
        .unwrap_or(&normalized)
        .trim_start_matches('/');
    if normalized.is_empty() {
        return false;
    }
    let included = trigger
        .paths
        .iter()
        .any(|glob| glob_matches(glob, normalized));
    if !included {
        return false;
    }
    let excluded = trigger
        .exclude_paths
        .iter()
        .any(|glob| glob_matches(glob, normalized));
    !excluded
}

/// Every trigger in `triggers` matched by at least one path in `paths`, paired with its sorted matched paths.
pub fn matching_triggers<'a>(
    triggers: &'a [WorkflowTrigger],
    paths: &[String],
) -> Vec<(&'a WorkflowTrigger, Vec<String>)> {
    let mut out = Vec::new();
    for trigger in triggers {
        let mut hits: Vec<String> = paths
            .iter()
            .filter(|p| trigger_matches_path(trigger, p))
            .cloned()
            .collect();
        hits.sort();
        hits.dedup();
        if !hits.is_empty() {
            out.push((trigger, hits));
        }
    }
    out
}

/// How a refusal says to put a published file back: from git in a folder, by saving its published text on a server.
pub(crate) fn restore(file: &str) -> String {
    if crate::served::served() {
        format!(
            "the published text of {file}{}",
            crate::served::within(file)
        )
    } else {
        format!("{file} (`git checkout -- {file}`)")
    }
}

/// `canon.yaml` `workflows:` of the repository at `repo`; the default (nothing configured) without a `canon.yaml` or a
/// `workflows:` section. The entry gate has already refused a section that breaks the canon.yaml schema.
pub fn config(repo: &Path) -> Result<Config, CliError> {
    let path = repo.join("canon.yaml");
    let text = match canon_store::eio::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => {
            return Err(crate::read_cause::config_error(format!(
                "canon.yaml could not be read: {e}"
            )));
        }
    };
    let document: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|e| crate::read_cause::config_error(format!("canon.yaml is not YAML: {e}")))?;
    let Some(section) = document.get("workflows") else {
        return Ok(Config::default());
    };
    if section.is_null() {
        return Ok(Config::default());
    }
    let section: WorkflowsSection = serde_yaml::from_value(section.clone()).map_err(|e| {
        crate::read_cause::config_error(format!("canon.yaml `workflows:` is malformed: {e}"))
    })?;
    if let Err((pointer, msg)) = validate_triggers(&section.triggers) {
        return Err(crate::read_cause::config_error(format!(
            "canon.yaml `{pointer}`: {msg}"
        )));
    }
    if let Err((pointer, msg)) = validate_min_versions(&section.min_versions) {
        return Err(crate::read_cause::config_error(format!(
            "canon.yaml `{pointer}`: {msg}"
        )));
    }
    if let Err((pointer, msg)) = validate_work_stages(&section.work_stages) {
        return Err(crate::read_cause::config_error(format!(
            "canon.yaml `{pointer}`: {msg}"
        )));
    }
    if let Some(verifier) = &section.approval_verifier
        && (verifier.trim().is_empty() || verifier.trim() != verifier)
    {
        return Err(crate::read_cause::config_error(
            "canon.yaml `/workflows/approval_verifier`: must be non-empty without surrounding whitespace",
        ));
    }
    Ok(Config {
        root: section.root.map(|p| slash(&p)),
        required: section.required.unwrap_or(false),
        patterns: section.patterns,
        scale: section.scale.map(|p| slash(&p)),
        triggers: section.triggers,
        works_since: section.works_since,
        min_versions: section.min_versions,
        work_stages: section.work_stages,
        require_surface: section.require_surface,
        unique_directive_work: section.unique_directive_work,
        single_assignee: section.single_assignee,
        approval_verifier: section.approval_verifier,
    })
}

fn slash(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}
