//! Loading the definitions from the working tree: every version file, its evidence schemas and the scale file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_model::files::workflow::{
    BUILT_IN_EVIDENCE_KINDS, ScaleFile, StepSelection, StepSelector, WorkflowFile,
};

use super::config::config;
use super::evidence_schema::EvidenceSchema;
use super::lock::{digest, read_lock};
use super::{Definitions, Problem, SCALE_KEY_PREFIX, Scale, SchemaRef, Version, escape};
use crate::cli_error::CliError;

impl Definitions {
    /// Read every definition of the repository at `repo` (module doc).
    pub fn load(repo: &Path) -> Result<Self, CliError> {
        let config = config(repo)?;
        let mut defs = Definitions {
            configured: config.root.is_some(),
            config,
            ..Definitions::default()
        };
        defs.lock = read_lock(repo, &mut defs.problems)?;
        let Some(root) = defs.config.root.clone() else {
            if !defs.config.triggers.is_empty() {
                defs.problems.push(Problem::new(
                    "canon.yaml",
                    "/workflows/triggers",
                    "`workflows.triggers` requires `workflows.root` to be configured",
                ));
            }
            if !defs.config.min_versions.is_empty() {
                defs.problems.push(Problem::new(
                    "canon.yaml",
                    "/workflows/min_versions",
                    "`workflows.min_versions` requires `workflows.root` to be configured",
                ));
            }
            return Ok(defs);
        };
        defs.check_patterns();
        defs.read_versions(repo, &root);
        defs.resolve_all();
        defs.check_hands_to();
        if let Some(scale) = defs.config.scale.clone() {
            defs.read_scale(repo, &root, &scale);
        }
        defs.check_triggers();
        defs.check_min_versions();
        defs.check_work_stage_schemas(repo);
        Ok(defs)
    }

    fn check_work_stage_schemas(&mut self, repo: &Path) {
        let profiles: Vec<(String, canon_model::files::canon_yaml::WorkStageProfile)> = self
            .config
            .work_stages
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (profile_name, profile) in profiles {
            let base = format!("/workflows/work_stages/{}", escape(&profile_name));
            if let Some(path) = &profile.require_prior_art_receipt_schema {
                let loaded = self
                    .schemas
                    .entry(path.clone())
                    .or_insert_with(|| EvidenceSchema::load(repo, path));
                if let Err(why) = &loaded.compiled {
                    self.problems.push(Problem::new(
                        "canon.yaml",
                        format!("{base}/require_prior_art_receipt_schema"),
                        format!("prior-art receipt schema {why}"),
                    ));
                }
            }
            if let Some(path) = &profile.require_close_receipt_schema {
                let loaded = self
                    .schemas
                    .entry(path.clone())
                    .or_insert_with(|| EvidenceSchema::load(repo, path));
                if let Err(why) = &loaded.compiled {
                    self.problems.push(Problem::new(
                        "canon.yaml",
                        format!("{base}/require_close_receipt_schema"),
                        format!("close receipt schema {why}"),
                    ));
                }
            }
            for (i, stage) in profile.stages.iter().enumerate() {
                if let Some(path) = &stage.require_receipt_schema {
                    let loaded = self
                        .schemas
                        .entry(path.clone())
                        .or_insert_with(|| EvidenceSchema::load(repo, path));
                    if let Err(why) = &loaded.compiled {
                        self.problems.push(Problem::new(
                            "canon.yaml",
                            format!("{base}/stages/{i}/require_receipt_schema"),
                            format!("stage receipt schema {why}"),
                        ));
                    }
                }
                for (j, entry) in stage.require_receipt_schema_by_actor.iter().enumerate() {
                    let loaded = self
                        .schemas
                        .entry(entry.schema.clone())
                        .or_insert_with(|| EvidenceSchema::load(repo, &entry.schema));
                    if let Err(why) = &loaded.compiled {
                        self.problems.push(Problem::new(
                            "canon.yaml",
                            format!("{base}/stages/{i}/require_receipt_schema_by_actor/{j}/schema"),
                            format!("actor-scoped stage receipt schema {why}"),
                        ));
                    }
                    for (k, path) in entry.hold_schemas.iter().enumerate() {
                        let loaded = self
                            .schemas
                            .entry(path.clone())
                            .or_insert_with(|| EvidenceSchema::load(repo, path));
                        if let Err(why) = &loaded.compiled {
                            self.problems.push(Problem::new(
                                "canon.yaml",
                                format!(
                                    "{base}/stages/{i}/require_receipt_schema_by_actor/{j}/hold_schemas/{k}"
                                ),
                                format!("actor-scoped stage receipt schema {why}"),
                            ));
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------------------------------------ reading

    fn check_patterns(&mut self) {
        for (kind, pattern) in &self.config.patterns {
            let pointer = format!("/workflows/patterns/{}", escape(kind));
            if BUILT_IN_EVIDENCE_KINDS.contains(&kind.as_str()) {
                self.problems.push(Problem::new("canon.yaml", pointer, format!("`{kind}` is a kind canon defines; a pattern belongs only to a kind the repository declares")));
            } else if let Err(e) = regex::Regex::new(pattern) {
                self.problems.push(Problem::new(
                    "canon.yaml",
                    pointer,
                    format!("not a regular expression: {e}"),
                ));
            }
        }
    }

    fn read_versions(&mut self, repo: &Path, root: &str) {
        let dir = repo.join(root);
        let entries = match sorted_entries(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                self.problems.push(Problem::new(
                    "canon.yaml",
                    "/workflows/root",
                    format!("`{root}` is not a directory canon can read: {e}"),
                ));
                return;
            }
        };
        for (name, path) in entries {
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                let files = match sorted_entries(&path) {
                    Ok(files) => files,
                    Err(e) => {
                        self.problems.push(Problem::new(
                            &format!("{root}/{name}"),
                            "",
                            format!("cannot be read: {e}"),
                        ));
                        continue;
                    }
                };
                for (file_name, file_path) in files {
                    if let Some(stem) = file_name.strip_suffix(".yaml") {
                        let file = format!("{root}/{name}/{file_name}");
                        self.read_version(repo, &file_path, &file, &name, stem);
                    }
                }
            } else if name.ends_with(".yaml") {
                self.problems.push(Problem::new(&format!("{root}/{name}"), "", "a workflow version belongs at <root>/<workflow-id>/<version>.yaml, not directly under the root"));
            }
        }
    }

    fn read_version(&mut self, repo: &Path, path: &Path, file: &str, dir: &str, stem: &str) {
        let key = format!("{dir}@{stem}");
        let bytes = match canon_store::eio::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.problems
                    .push(Problem::new(file, "", format!("cannot be read: {e}")));
                self.broken.insert(key);
                return;
            }
        };
        let digest = digest(&bytes);
        let def = parse_file::<WorkflowFile>(
            &bytes,
            file,
            crate::file_schema::File::Workflow,
            &mut self.problems,
        );
        if let Some(def) = &def {
            if def.id != dir {
                self.problems.push(Problem::new(
                    file,
                    "/id",
                    format!("id `{}` does not match its directory `{dir}`", def.id),
                ));
            }
            if def.version != stem {
                self.problems.push(Problem::new(
                    file,
                    "/version",
                    format!(
                        "version `{}` does not match its file name `{stem}.yaml`",
                        def.version
                    ),
                ));
            }
        }
        if def.is_none() || self.problems.iter().any(|p| p.file == file) {
            self.broken.insert(key.clone());
        }
        let schemas = def
            .as_ref()
            .map_or_default(|def| self.read_schemas(repo, def));
        self.versions.insert(
            key.clone(),
            Version {
                key,
                file: file.to_string(),
                digest,
                def,
                schemas,
            },
        );
    }

    /// The schemas `def`'s entries name, each file read once per load.
    fn read_schemas(&mut self, repo: &Path, def: &WorkflowFile) -> Vec<SchemaRef> {
        let mut named = Vec::new();
        for (i, entry) in def.steps.iter().enumerate() {
            if entry.remove == Some(true) {
                continue;
            }
            let specs = [
                ("evidence", entry.evidence.as_ref()),
                (
                    "verify/evidence",
                    entry.verify.as_ref().and_then(|v| v.evidence.as_ref()),
                ),
            ];
            for (field, spec) in specs {
                let Some(path) = spec.and_then(|spec| spec.schema.as_ref()) else {
                    continue;
                };
                self.schemas
                    .entry(path.clone())
                    .or_insert_with(|| EvidenceSchema::load(repo, path));
                named.push(SchemaRef {
                    pointer: format!("/steps/{i}/{field}/schema"),
                    path: path.clone(),
                });
            }
        }
        named
    }

    fn read_scale(&mut self, repo: &Path, root: &str, file: &str) {
        if file == root || file.starts_with(&format!("{root}/")) {
            self.problems.push(Problem::new(
                "canon.yaml",
                "/workflows/scale",
                format!("the scale file `{file}` lies under `workflows.root` (`{root}`); it belongs outside it"),
            ));
        }
        let bytes = match canon_store::eio::read(repo.join(file)) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.problems.push(Problem::new(
                    "canon.yaml",
                    "/workflows/scale",
                    format!("the scale file `{file}` cannot be read: {e}"),
                ));
                self.scale = Some(Scale {
                    file: file.to_string(),
                    key: None,
                    digest: String::new(),
                    def: None,
                });
                return;
            }
        };
        let digest = digest(&bytes);
        let def = parse_file::<ScaleFile>(
            &bytes,
            file,
            crate::file_schema::File::Scale,
            &mut self.problems,
        );
        if let Some(def) = &def {
            self.check_scale(file, def);
        }
        self.scale = Some(Scale {
            file: file.to_string(),
            key: def
                .as_ref()
                .map(|d| format!("{SCALE_KEY_PREFIX}{}", d.version)),
            digest,
            def,
        });
    }

    fn check_scale(&mut self, file: &str, def: &ScaleFile) {
        let mut ids = BTreeSet::new();
        // criterion id -> (text, type, highest threshold so far, level index)
        let mut criteria: BTreeMap<&str, (&str, Option<&str>, Option<f64>)> = BTreeMap::new();
        let all_steps: BTreeSet<&str> = self
            .effective
            .values()
            .flat_map(|e| e.steps.iter().map(|s| s.id.as_str()))
            .collect();
        for (i, level) in def.levels.iter().enumerate() {
            let at = format!("/levels/{i}");
            if !ids.insert(level.id.as_str()) {
                self.problems.push(Problem::new(
                    file,
                    format!("{at}/id"),
                    format!("duplicate level id `{}`", level.id),
                ));
            }
            for (j, criterion) in level.criteria.iter().enumerate() {
                let cat = format!("{at}/criteria/{j}");
                let Some(kind) = criterion.answer_type() else {
                    self.problems.push(Problem::new(file, cat, "a criterion sets exactly one of `yes: true`, `no: true` and `atLeast: <n>`"));
                    continue;
                };
                match criteria.get_mut(criterion.id.as_str()) {
                    None => {
                        criteria.insert(
                            criterion.id.as_str(),
                            (
                                criterion.text.as_str(),
                                Some(kind.as_str()),
                                criterion.at_least,
                            ),
                        );
                    }
                    Some((text, seen_kind, highest)) => {
                        if *text != criterion.text {
                            self.problems.push(Problem::new(file, format!("{cat}/text"), format!("criterion `{}` has another text than in a lighter level; it keeps one text in every level", criterion.id)));
                        }
                        if *seen_kind != Some(kind.as_str()) {
                            self.problems.push(Problem::new(file, cat.clone(), format!("criterion `{}` is a {} question here and a {} question in a lighter level", criterion.id, kind.as_str(), seen_kind.unwrap_or("?"))));
                        }
                        if let (Some(previous), Some(now)) = (*highest, criterion.at_least) {
                            if now < previous {
                                self.problems.push(Problem::new(file, format!("{cat}/atLeast"), format!("criterion `{}` needs at least {now} here, less than the {previous} of a lighter level: thresholds do not decrease with heavier levels", criterion.id)));
                            } else {
                                *highest = Some(now);
                            }
                        }
                    }
                }
            }
            for (j, workflow) in level.always.iter().enumerate() {
                if !self.versions.contains_key(&workflow.0) {
                    self.problems.push(Problem::new(
                        file,
                        format!("{at}/always/{j}"),
                        format!("`{}` names no workflow version", workflow.0),
                    ));
                }
            }
            if let Some(StepSelection::Some(selectors)) = &level.steps {
                for (j, selector) in selectors.iter().enumerate() {
                    if let StepSelector::Step(id) = selector
                        && !all_steps.contains(id.as_str())
                    {
                        self.problems.push(Problem::new(
                            file,
                            format!("{at}/steps/{j}"),
                            format!("`{id}` names no step of any workflow"),
                        ));
                    }
                }
            }
        }
    }
}

fn sorted_entries(dir: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut entries: Vec<(String, PathBuf)> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().to_string(),
                entry.path(),
            )
        })
        .collect();
    entries.sort();
    Ok(entries)
}

/// `bytes` as a document of `schema`: its schema violations as problems, and the parsed value when there are none.
fn parse_file<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    file: &str,
    schema: crate::file_schema::File,
    problems: &mut Vec<Problem>,
) -> Option<T> {
    let yaml: serde_yaml::Value = match serde_yaml::from_slice(bytes) {
        Ok(yaml) => yaml,
        Err(e) => {
            problems.push(Problem::new(file, "", format!("not YAML: {e}")));
            return None;
        }
    };
    let violations = crate::file_schema::yaml_value_violations(schema, yaml.clone());
    if !violations.is_empty() {
        for violation in violations {
            problems.push(Problem::new(file, violation.pointer, violation.message));
        }
        return None;
    }
    match serde_yaml::from_value::<T>(yaml) {
        Ok(value) => Some(value),
        Err(e) => {
            problems.push(Problem::new(file, "", e.to_string()));
            None
        }
    }
}
