//! The committed schemas of the files canon users write (0.57, #237), as the validators the readers run: compiled once
//! from the same `canon_model::schema_export::file_schemas` the committed `crates/canon-model/schemas/*.schema.json`
//! are generated from, never from a second copy.

use std::sync::LazyLock;

/// A file with a committed schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum File {
    CanonYaml,
    PolicyYaml,
    PolicyApproval,
    ApprovalRelay,
    Workflow,
    Scale,
}

impl File {
    /// The schema's file name under `crates/canon-model/schemas/`.
    pub const fn schema(self) -> &'static str {
        match self {
            File::CanonYaml => "canon-yaml.schema.json",
            File::PolicyYaml => "policy-yaml.schema.json",
            File::PolicyApproval => "policy-approval.schema.json",
            File::ApprovalRelay => "approval-relay.schema.json",
            File::Workflow => "workflow.schema.json",
            File::Scale => "scale.schema.json",
        }
    }

    /// The published format `canon schema <name>` answers with (0.58): `workflow` and `scale`.
    pub fn format(name: &str) -> Option<File> {
        match name {
            "workflow" => Some(File::Workflow),
            "scale" => Some(File::Scale),
            _ => None,
        }
    }

    /// The name the catalog's `schemas` answer keys the format by (`Workflow` for `workflow/1`, `Scale` for `scale/1`;
    /// a catalog schema name is one word of letters and digits); the file name for the others.
    pub const fn schema_name(self) -> &'static str {
        match self {
            File::Workflow => "Workflow",
            File::Scale => "Scale",
            other => other.schema(),
        }
    }

    /// The schema as a JSON value (`canon schema workflow|scale --json` prints it).
    pub fn document(self) -> &'static serde_json::Value {
        &compiled(self).0
    }
}

type CompiledFileSchema = (serde_json::Value, jsonschema::Validator);

fn compile_one(name: &'static str) -> CompiledFileSchema {
    let schema = canon_model::schema_export::file_schema(name)
        .unwrap_or_else(|| panic!("missing generated file schema {name}"));
    let schema = serde_json::to_value(&schema)
        .expect("a schemars-generated schema always serializes to JSON");
    let validator = jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .unwrap_or_else(|e| panic!("the schema {name} does not compile: {e}"));
    (schema, validator)
}

fn compiled(file: File) -> &'static CompiledFileSchema {
    static CANON_YAML: LazyLock<CompiledFileSchema> =
        LazyLock::new(|| compile_one(File::CanonYaml.schema()));
    static POLICY_YAML: LazyLock<CompiledFileSchema> =
        LazyLock::new(|| compile_one(File::PolicyYaml.schema()));
    static POLICY_APPROVAL: LazyLock<CompiledFileSchema> =
        LazyLock::new(|| compile_one(File::PolicyApproval.schema()));
    static APPROVAL_RELAY: LazyLock<CompiledFileSchema> =
        LazyLock::new(|| compile_one(File::ApprovalRelay.schema()));
    static WORKFLOW: LazyLock<CompiledFileSchema> =
        LazyLock::new(|| compile_one(File::Workflow.schema()));
    static SCALE: LazyLock<CompiledFileSchema> =
        LazyLock::new(|| compile_one(File::Scale.schema()));

    match file {
        File::CanonYaml => &CANON_YAML,
        File::PolicyYaml => &POLICY_YAML,
        File::PolicyApproval => &POLICY_APPROVAL,
        File::ApprovalRelay => &APPROVAL_RELAY,
        File::Workflow => &WORKFLOW,
        File::Scale => &SCALE,
    }
}

/// One place a document breaks its schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// The JSON pointer of the value, `""` for the document itself; for a key the schema does not have, the pointer of
    /// that key.
    pub pointer: String,
    pub message: String,
    /// The violation is a key the schema does not have.
    pub unknown_key: bool,
}

impl Violation {
    /// The top-level key the violation is in, if it is inside one.
    pub fn top_key(&self) -> Option<&str> {
        self.pointer.split('/').nth(1)
    }

    /// A key the schema does not have at the top level of the document.
    pub fn is_unknown_top_level_key(&self) -> bool {
        self.unknown_key && self.pointer.matches('/').count() == 1
    }
}

impl std::fmt::Display for Violation {
    /// The location in the dotted spelling a reader of the YAML knows (`write.promote`) and as the JSON pointer the
    /// schema speaks (`/write/promote`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.pointer.is_empty() {
            return write!(f, "at the top level: {}", self.message);
        }
        let dotted = self.pointer[1..].replace('/', ".");
        write!(f, "at `{dotted}` (`{}`): {}", self.pointer, self.message)
    }
}

/// Every place `value` breaks the schema of `file`, in the validator's order; empty when it conforms.
pub fn violations(file: File, value: &serde_json::Value) -> Vec<Violation> {
    let mut out = Vec::new();
    for error in compiled(file).1.iter_errors(value) {
        push_deepest(&error, &mut out);
    }
    out
}

/// `error` as the violations a reader can act on. A key the schema does not have is one violation at that key. An
/// optional value is `anyOf: [<schema>, null]` and a documented enum a `oneOf` of constants, so their failure says
/// only that no branch matched. The `null` branch is dropped (nobody meant an empty section); a set of constants is
/// named as the values allowed; otherwise the branch whose errors reach deepest into the document names the actual
/// place (`/write/promote`, not `/write`), the first one on a tie.
fn push_deepest(error: &jsonschema::ValidationError<'_>, out: &mut Vec<Violation>) {
    use jsonschema::error::{TypeKind, ValidationErrorKind};
    let here = |message: String| Violation {
        pointer: error.instance_path().as_str().to_string(),
        message,
        unknown_key: false,
    };
    if let ValidationErrorKind::AdditionalProperties { unexpected } = error.kind() {
        for key in unexpected {
            out.push(Violation {
                pointer: format!(
                    "{}/{}",
                    error.instance_path().as_str(),
                    key.replace('~', "~0").replace('/', "~1")
                ),
                message: format!("`{key}` is not a key canon knows here"),
                unknown_key: true,
            });
        }
        return;
    }
    let (ValidationErrorKind::AnyOf { context } | ValidationErrorKind::OneOfNotValid { context }) =
        error.kind()
    else {
        out.push(here(error.to_string()));
        return;
    };
    let null_only = |branch: &&Vec<jsonschema::ValidationError<'static>>| matches!(branch.as_slice(), [only] if matches!(only.kind(), ValidationErrorKind::Type { kind: TypeKind::Single(jsonschema::JsonType::Null) }));
    let branches: Vec<&Vec<jsonschema::ValidationError<'static>>> = context
        .iter()
        .filter(|branch| !branch.is_empty())
        .filter(|b| !null_only(b))
        .collect();
    let constants: Option<Vec<String>> = branches
        .iter()
        .map(|branch| match branch.as_slice() {
            [only] => match only.kind() {
                ValidationErrorKind::Constant { expected_value } => {
                    Some(expected_value.to_string())
                }
                _ => None,
            },
            _ => None,
        })
        .collect();
    if let Some(constants) = constants.filter(|c| !c.is_empty()) {
        out.push(here(format!(
            "{} is not one of {}",
            error.instance(),
            constants.join(", ")
        )));
        return;
    }
    let depth = |branch: &Vec<jsonschema::ValidationError<'static>>| {
        branch
            .iter()
            .map(|e| e.instance_path().as_str().matches('/').count())
            .max()
    };
    let deepest = branches
        .iter()
        .fold(None::<&Vec<_>>, |best, branch| match best {
            Some(best) if depth(best) >= depth(branch) => Some(best),
            _ => Some(branch),
        });
    let own_depth = error.instance_path().as_str().matches('/').count();
    match deepest {
        Some(branch) if branches.len() == 1 || depth(branch) > Some(own_depth) => {
            for inner in branch {
                push_deepest(inner, out);
            }
        }
        _ => out.push(here(error.to_string())),
    }
}

/// [`violations`] of a YAML document. `None` when the text is not YAML: the file's own reader refuses that as it
/// always has. An empty document is an empty mapping, which every reader reads as "nothing set".
pub fn yaml_violations(file: File, text: &str) -> Option<Vec<Violation>> {
    let yaml: serde_yaml::Value = serde_yaml::from_str(text).ok()?;
    Some(yaml_value_violations(file, yaml))
}

/// [`yaml_violations`] of a parsed document.
pub fn yaml_value_violations(file: File, yaml: serde_yaml::Value) -> Vec<Violation> {
    let yaml = if yaml.is_null() {
        serde_yaml::Value::Mapping(serde_yaml::Mapping::new())
    } else {
        yaml
    };
    match serde_json::to_value(&yaml) {
        Ok(value) => violations(file, &value),
        Err(e) => vec![Violation {
            pointer: String::new(),
            message: format!("not a document of string keys: {e}"),
            unknown_key: false,
        }],
    }
}

/// The top-level keys the schema of `file` declares, in its order.
pub fn top_level_keys(file: File) -> Vec<&'static str> {
    compiled(file)
        .0
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .map_or_else(Vec::new, |properties| {
            properties.keys().map(String::as_str).collect()
        })
}

/// `violations` in one line: `at `/a`: …; at `/b`: …`.
pub fn describe(violations: &[Violation]) -> String {
    violations
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// artifact.schema.01 (F1): every committed schema compiles as a validator, and a document of each kind that canon
    /// writes itself conforms.
    #[test]
    fn artifact_schema_01_the_documents_canon_writes_conform() {
        let approval = serde_json::json!({
            "policy_digest": format!("sha256:{}", "a".repeat(64)),
            "approved_by": "alex",
            "approved_at": "2026-12-14T13:24:33Z",
            "note": null,
            "relay": {"role": "orchestrator", "actor": "reviewer-1", "tool": "chat"}
        });
        assert_eq!(violations(File::PolicyApproval, &approval), []);
        let relay = serde_json::json!([{"digest": format!("sha256:{}", "b".repeat(64)), "ref": "ticket:257"}]);
        assert_eq!(violations(File::ApprovalRelay, &relay), []);
        assert_eq!(yaml_violations(File::CanonYaml, ""), Some(Vec::new()));
        assert_eq!(yaml_violations(File::PolicyYaml, ""), Some(Vec::new()));
    }

    /// Every section of canon.yaml with a valid value: the fixture of format.files.03.
    const EVERY_SECTION: &str = "\
storage:
  mode: local
  attachments: git
remote:
  url: http://127.0.0.1:9
  repository: o/r
plans:
  sources:
    - dialect: superpowers
      root: plans
specs:
  roots:
    - id: canon
      root: .canon/specs
      former_roots: [spec/canon]
artifacts:
  native_records: true
skills:
  providers: [claude, omp]
language: ko
write:
  promote: auto
approval:
  relay: deny
code:
  exclude: [docs/**]
briefs:
  require_refs:
    design:
      paths: [docs/design/**]
      anchor: true
      pin: default-branch
    modules:
      map: docs/modules.md#modules
    imports:
      required: true
learn:
  root: .canon/learn
  roles: [reviewer]
  promotion:
    reviewer:
      mode: occurrence
      n_min: 3
      window_days: 30
  demotion:
    hard_delete: false
webhook:
  enabled: true
no_rollback:
  window_hours: 48
workflows:
  root: workflows
  required: true
  patterns:
    ticket: \"^[A-Z]+-[0-9]+$\"
  scale: scale/1.0.0.yaml
roadmap:
  path: spec/roadmap.json
  status_path: spec/status.json
  max_status_age_hours: 48
  require_present: true
items:
  sources:
    - {id: design, headings: \"docs/*.md\"}
    - {id: screens, json: docs/screens.json, list: /screens, item: id, title: name, parent: section}
works:
  silent_after_hours: 8
directives:
  non_implementing:
    performers: [auditor]
";

    /// format.files.03 (F1, failure path): one canon.yaml carrying all nineteen sections (0.58 added `workflows`, 0.60 added `roadmap`, 0.64 `items` and `works`, 0.83 `directives`) validates against
    /// `canon-yaml.schema.json` and every section's reader reads it; a key a reader reads but the schema lacks would
    /// fail the validation here.
    #[test]
    fn format_files_03_a_canon_yaml_with_every_section_validates_and_reads() {
        assert_eq!(top_level_keys(File::CanonYaml).len(), 19);
        let doc: serde_yaml::Mapping = serde_yaml::from_str(EVERY_SECTION).unwrap();
        let mut keys: Vec<&str> = doc.keys().filter_map(serde_yaml::Value::as_str).collect();
        let mut known = top_level_keys(File::CanonYaml);
        keys.sort_unstable();
        known.sort_unstable();
        assert_eq!(keys, known);
        assert_eq!(
            yaml_violations(File::CanonYaml, EVERY_SECTION),
            Some(Vec::new())
        );

        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        let canon_yaml = repo.join("canon.yaml");
        std::fs::write(&canon_yaml, EVERY_SECTION).unwrap();
        std::fs::create_dir_all(repo.join("plans")).unwrap();
        std::fs::create_dir_all(repo.join(".canon/specs")).unwrap();
        std::fs::create_dir_all(repo.join("docs")).unwrap();
        std::fs::write(
            repo.join("docs/modules.md"),
            "# Modules\n\n```yaml\nmodules:\n  - name: cli\n```\n",
        )
        .unwrap();
        canon_store::storage::StorageConfig::from_yaml(EVERY_SECTION).unwrap();
        let plans = crate::plans::load_plan_sources_from_config(&canon_yaml, repo).unwrap();
        assert_eq!(plans.len(), 1);
        assert_eq!(
            crate::inventory::load_spec_roots(&canon_yaml)
                .unwrap()
                .len(),
            1
        );
        assert!(
            crate::artifact_ingest::load_artifact_source_config(repo, EVERY_SECTION).native_records
        );
        assert_eq!(
            crate::skills::configured_providers(&canon_yaml)
                .unwrap()
                .map(|p| p.len()),
            Some(2)
        );
        assert!(
            crate::language::declared_from_yaml(EVERY_SECTION)
                .unwrap()
                .is_some()
        );
        assert_eq!(
            crate::write_mode::configured_promote_mode(&canon_yaml).unwrap(),
            canon_model::files::canon_yaml::PromoteMode::Auto
        );
        assert_eq!(crate::relay::relay_allowed(repo), Ok(false));
        assert_eq!(crate::git_rev::code_exclude(repo).unwrap(), ["docs/**"]);
        assert!(
            crate::brief_refs::RequireRefs::load(repo)
                .unwrap()
                .is_some()
        );
        let learn = canon_learn::LearnConfig::from_manifest(EVERY_SECTION).unwrap();
        assert_eq!(learn.extra_roles.len(), 1);
        let webhook = canon_learn::WebhookConfig::from_manifest(EVERY_SECTION).unwrap();
        assert!(webhook.enabled);
        let workflows = crate::workflow::define::config(repo).unwrap();
        assert_eq!(workflows.root.as_deref(), Some("workflows"));
        assert!(workflows.required);
        assert_eq!(workflows.patterns.len(), 1);
        assert_eq!(workflows.scale.as_deref(), Some("scale/1.0.0.yaml"));
        std::fs::write(repo.join("docs/screens.json"), r#"{"screens": []}"#).unwrap();
        canon_store::git::GitCall::new(repo)
            .args(["init", "-q"])
            .run()
            .unwrap();
        assert_eq!(
            crate::works::items::Items::read(repo).unwrap().sources[0].headings_without_id,
            Some(1)
        );
        let roadmap = crate::roadmap::load_roadmap_section(repo).unwrap();
        assert!(roadmap.is_some());
        let non_implementing = crate::directives::read::non_implementing_config(repo);
        assert_eq!(non_implementing.performers, vec!["auditor"]);
    }
}
